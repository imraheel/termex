//! The session task: connect → verify host → authenticate → shell, then relay data.
//!
//! One SSH connection can carry several shells (channels), like OpenSSH's ControlMaster: a
//! split pane opens a new shell on its neighbour's connection instead of logging in again.
//! The connection closes when the last shell using it ends.
//!
//! Jump hosts: log in to the first hop, open a `direct-tcpip` channel through it to the next
//! hop, and run a new SSH handshake over that channel; repeat. Hop connections come from a
//! shared [`ConnectionPool`](crate::ConnectionPool), so tabs behind the same bastion log in
//! to it once.
//!
//! Reading and writing use separate tasks (the channel is split), so keystrokes such as
//! Ctrl+C go out immediately even while output is being throttled by backpressure.

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use russh::client;
use russh::{Channel, ChannelMsg};
use termex_session::{ExitInfo, SessionBackend, SessionError, SessionInfo, SpawnedSession};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};

use crate::auth::{AuthContext, AuthError, authenticate};
use crate::connection::{ConnSlot, Connection, ConnectionRef, Handle};
use crate::hostkey::{ClientHandler, Rejection};
use crate::{Prompter, Resolved, SshOptions, SshTarget, resolve};

/// Output chunks buffered before the reader waits (backpressure, as for local shells).
const OUTPUT_QUEUE: usize = 16;

enum Cmd {
    Data(Vec<u8>),
    Resize(u16, u16),
}

struct SshBackend {
    commands: mpsc::UnboundedSender<Cmd>,
    /// Sending (or dropping) this stops the connection; the task then reports the exit.
    stop: Mutex<Option<oneshot::Sender<()>>>,
    title: String,
}

impl SessionBackend for SshBackend {
    fn write(&self, data: Vec<u8>) -> Result<(), SessionError> {
        self.commands
            .send(Cmd::Data(data))
            .map_err(|_| SessionError::Closed)
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<(), SessionError> {
        self.commands
            .send(Cmd::Resize(cols, rows))
            .map_err(|_| SessionError::Closed)
    }

    fn close(&self) {
        if let Some(stop) = self.stop.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = stop.send(());
        }
    }

    fn info(&self) -> SessionInfo {
        SessionInfo {
            title: Some(self.title.clone()),
            ..SessionInfo::default()
        }
    }
}

pub struct SshSpawned {
    pub session: SpawnedSession,
    /// Pass to a later [`spawn_ssh`] to open another shell on this connection.
    pub connection: ConnectionRef,
}

/// Start a remote shell in the background. With `reuse`, opens it on that session's
/// connection (waiting for it to log in first); if that isn't possible, connects normally.
/// Must be called inside a Tokio runtime.
pub fn spawn_ssh(
    target: SshTarget,
    options: SshOptions,
    prompter: Prompter,
    reuse: Option<ConnectionRef>,
) -> SshSpawned {
    let resolved = resolve(
        &target,
        options.ssh_config.as_deref(),
        &options.default_identities,
    );
    let (out_tx, out_rx) = mpsc::channel::<Bytes>(OUTPUT_QUEUE);
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (exit_tx, exit_rx) = oneshot::channel();
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let (slot, state_rx) = ConnSlot::new();
    let title = match resolved.jump.last() {
        Some(hop) => format!("{} via {}", resolved.label(), hop.alias),
        None => resolved.label(),
    };

    tokio::spawn(async move {
        let out = Output(out_tx);
        let task = Task {
            target: &resolved,
            options: &options,
            prompter: &prompter,
            out: &out,
            slot: &slot,
        };
        let result = task.run(reuse, cmd_rx, stop_rx).await;
        // Splits waiting for this login learn whether it failed.
        drop(slot);
        let info = match result {
            Ok(info) => info,
            Err(message) => {
                out.line(&format!("\x1b[31m{message}\x1b[0m")).await;
                ExitInfo {
                    code: None,
                    message: Some(message),
                }
            }
        };
        let _ = exit_tx.send(info);
    });

    SshSpawned {
        session: SpawnedSession {
            backend: Box::new(SshBackend {
                commands: cmd_tx,
                stop: Mutex::new(Some(stop_tx)),
                title,
            }),
            output: out_rx,
            exit: exit_rx,
        },
        connection: ConnectionRef(state_rx),
    }
}

struct Output(mpsc::Sender<Bytes>);

impl Output {
    async fn raw(&self, data: Bytes) -> bool {
        self.0.send(data).await.is_ok()
    }

    /// A status line in the terminal, dimmed unless it carries its own colors.
    async fn status(&self, text: &str) {
        self.line(&format!("\x1b[2m{text}\x1b[0m")).await;
    }

    async fn line(&self, text: &str) {
        let _ = self.0.send(Bytes::from(format!("{text}\r\n"))).await;
    }
}

const STOPPED: ExitInfo = ExitInfo {
    code: None,
    message: None,
};

/// Await `$fut`, or return early if the session was closed meanwhile. Returning drops the
/// pending work (socket, open prompt, half-open channel).
macro_rules! or_stop {
    ($stop:expr, $fut:expr) => {
        tokio::select! {
            r = $fut => r,
            _ = &mut *$stop => return Ok(STOPPED),
        }
    };
}

struct Task<'a> {
    target: &'a Resolved,
    options: &'a SshOptions,
    prompter: &'a Prompter,
    out: &'a Output,
    slot: &'a ConnSlot,
}

impl Task<'_> {
    async fn run(
        &self,
        reuse: Option<ConnectionRef>,
        commands: mpsc::UnboundedReceiver<Cmd>,
        mut stop: oneshot::Receiver<()>,
    ) -> Result<ExitInfo, String> {
        let stop = &mut stop;
        let mut opened = None;
        if let Some(mut shared) = reuse {
            if let Some(conn) = or_stop!(stop, shared.wait()) {
                self.out
                    .status(&format!(
                        "Opening a new shell on the connection to {}…",
                        self.target.label()
                    ))
                    .await;
                match or_stop!(stop, self.open_shell(&conn)) {
                    Ok(channel) => opened = Some((conn, channel)),
                    // E.g. the server's MaxSessions limit: fall back to a separate login.
                    Err(e) => {
                        self.out
                            .status(&format!("{e} Connecting separately…"))
                            .await
                    }
                }
            }
        }
        let (conn, channel) = match opened {
            Some(pair) => pair,
            None => {
                let conn = or_stop!(stop, self.connect())?;
                let channel = or_stop!(stop, self.open_shell(&conn))?;
                (conn, channel)
            }
        };
        self.slot.ready(&conn);
        Ok(self.relay(&conn, channel, commands, stop).await)
    }

    /// Connect through the jump hosts (if any) to the target, logging in at each hop.
    async fn connect(&self) -> Result<Arc<Connection>, String> {
        let hops = &self.target.jump;
        let mut via: Option<Arc<Connection>> = None;
        let mut key = String::new();
        for (i, hop) in hops.iter().enumerate() {
            // The chain so far identifies the hop connection, for sharing.
            key.push_str(&hop.key());
            key.push_str(" > ");
            let prev = via.clone();
            let role = format!("jump host {} of {}", i + 1, hops.len());
            let conn = self
                .options
                .pool
                .get_or_connect(&key, || async {
                    let handle = self.connect_hop(hop, prev.as_deref(), Some(&role)).await?;
                    Ok(Arc::new(Connection::new(handle, prev)))
                })
                .await
                .map_err(|e| format!("Jump host {}: {e}", hop.alias))?;
            via = Some(conn);
        }
        let handle = self.connect_hop(self.target, via.as_deref(), None).await?;
        Ok(Arc::new(Connection::new(handle, via)))
    }

    /// Reach `target` (directly, or through `via`), check its host key and log in.
    async fn connect_hop(
        &self,
        target: &Resolved,
        via: Option<&Connection>,
        role: Option<&str>,
    ) -> Result<Handle, String> {
        let (options, out) = (self.options, self.out);
        let what = match role {
            Some(role) => format!("{} ({role})", target.alias),
            None => target.alias.clone(),
        };
        let addr = format!("{}:{}", target.host, target.port);
        let stream: Box<dyn Stream> = match via {
            None => {
                out.status(&format!("Connecting to {what} at {addr}…"))
                    .await;
                let tcp = tokio::time::timeout(
                    options.connect_timeout,
                    TcpStream::connect((target.host.as_str(), target.port)),
                )
                .await
                .map_err(|_| format!("Connection to {addr} timed out."))?
                .map_err(|e| format!("Could not connect to {addr}: {e}"))?;
                let _ = tcp.set_nodelay(true);
                Box::new(tcp)
            }
            Some(via) => {
                out.status(&format!(
                    "Connecting to {what} at {addr} through the jump host…"
                ))
                .await;
                let channel = tokio::time::timeout(
                    options.connect_timeout,
                    via.handle().channel_open_direct_tcpip(
                        target.host.as_str(),
                        target.port.into(),
                        "127.0.0.1",
                        0,
                    ),
                )
                .await
                .map_err(|_| format!("The jump host timed out connecting to {addr}."))?
                .map_err(|e| format!("The jump host could not connect to {addr}: {e}"))?;
                Box::new(channel.into_stream())
            }
        };

        let rejection = Arc::new(Mutex::new(None));
        let handler = ClientHandler {
            host: target.host.clone(),
            port: target.port,
            known_hosts: options.known_hosts.clone(),
            prompter: self.prompter.clone(),
            rejection: rejection.clone(),
        };
        let config = Arc::new(client::Config {
            keepalive_interval: Some(target.keepalive.unwrap_or(options.keepalive_interval)),
            keepalive_max: options.keepalive_max,
            nodelay: true,
            ..Default::default()
        });

        let handshake = client::connect_stream(config, stream, handler);
        let mut handle = match tokio::time::timeout(options.connect_timeout * 4, handshake).await {
            Ok(Ok(h)) => h,
            Ok(Err(e)) => {
                let why = rejection.lock().unwrap_or_else(|e| e.into_inner()).take();
                return Err(match why {
                    Some(Rejection::Declined) => "Host key not accepted. Connection closed.".into(),
                    Some(Rejection::Changed { known_hosts, line }) => format!(
                        "WARNING: the host key for {} has CHANGED. This could mean someone is intercepting the \
                         connection. Connection refused.\r\nIf you expect the change (e.g. the server was reinstalled), \
                         remove the old key (line {line} of {}) with: ssh-keygen -R {}",
                        target.host,
                        known_hosts.display(),
                        known_hosts_name(&target.host, target.port),
                    ),
                    Some(Rejection::Error(msg)) => format!("Could not check the host key: {msg}"),
                    None => format!("SSH handshake with {} failed: {e}", target.host),
                });
            }
            // Generous: the user may be reading the host key dialog.
            Err(_) => return Err(format!("SSH handshake with {} timed out.", target.host)),
        };

        let ctx = AuthContext {
            target,
            prompter: self.prompter,
            use_agent: options.use_agent,
            secrets: options.secrets.clone(),
            can_save: options.can_save_secrets,
        };
        let method = match authenticate(&mut handle, &ctx).await {
            Ok(m) => m,
            Err(AuthError::Cancelled) => return Err("Authentication cancelled.".into()),
            Err(e) => return Err(format!("{}: {e}", target.label())),
        };
        out.status(&format!(
            "Authenticated as {} on {} ({method}).",
            target.user, target.alias
        ))
        .await;
        Ok(handle)
    }

    /// Open a channel with a terminal and a login shell.
    async fn open_shell(&self, conn: &Connection) -> Result<Channel<client::Msg>, String> {
        let options = self.options;
        let channel = conn
            .handle()
            .channel_open_session()
            .await
            .map_err(|e| format!("Could not open a session: {e}."))?;
        for (k, v) in &options.env {
            // Servers usually only accept LANG/LC_*; a refusal is harmless.
            let _ = channel.set_env(false, k.as_str(), v.as_str()).await;
        }
        channel
            .request_pty(
                true,
                &options.term,
                options.cols.into(),
                options.rows.into(),
                0,
                0,
                &[],
            )
            .await
            .map_err(|e| format!("Could not allocate a terminal: {e}."))?;
        channel
            .request_shell(true)
            .await
            .map_err(|e| format!("Could not start a shell: {e}."))?;
        Ok(channel)
    }

    /// Pass data both ways until the shell ends, the connection drops or the pane closes.
    async fn relay(
        &self,
        conn: &Connection,
        channel: Channel<client::Msg>,
        mut commands: mpsc::UnboundedReceiver<Cmd>,
        stop: &mut oneshot::Receiver<()>,
    ) -> ExitInfo {
        let out = self.out;
        let (mut reader, writer) = channel.split();
        let writer = Arc::new(writer);
        let writer_task = tokio::spawn({
            let writer = writer.clone();
            async move {
                while let Some(cmd) = commands.recv().await {
                    let result = match cmd {
                        Cmd::Data(data) => writer.data_bytes(data).await,
                        Cmd::Resize(cols, rows) => {
                            writer.window_change(cols.into(), rows.into(), 0, 0).await
                        }
                    };
                    if result.is_err() {
                        break;
                    }
                }
            }
        });

        let mut code = None;
        let mut message = None;
        loop {
            let msg = tokio::select! {
                msg = reader.wait() => msg,
                _ = &mut *stop => {
                    // Pane closed: end this shell only; other panes may share the connection.
                    let _ = writer.close().await;
                    writer_task.abort();
                    return STOPPED;
                }
            };
            match msg {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    // stderr goes to the same terminal, as with a real PTY.
                    if !out.raw(Bytes::copy_from_slice(&data)).await {
                        break;
                    }
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
                Some(ChannelMsg::ExitSignal {
                    signal_name,
                    error_message,
                    ..
                }) => {
                    message = Some(
                        format!("Remote shell killed by signal {signal_name:?} {error_message}")
                            .trim()
                            .to_string(),
                    );
                }
                Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
        writer_task.abort();

        if code.is_none() && message.is_none() && conn.is_closed() {
            // The connection dropped rather than the shell exiting.
            message = Some(format!("Connection to {} lost.", self.target.alias));
        }
        ExitInfo { code, message }
    }
}

/// A byte stream an SSH handshake can run over: TCP, or a channel through a jump host.
trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// The host name as `ssh-keygen -R` expects it.
fn known_hosts_name(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_owned()
    } else {
        format!("'[{host}]:{port}'")
    }
}

/// Connect and log in (through any jump hosts) without starting a shell, to check a profile.
/// Returns the progress messages that would have been shown in the terminal.
pub async fn test_connection(
    target: SshTarget,
    options: SshOptions,
    prompter: Prompter,
) -> Result<Vec<String>, String> {
    let resolved = resolve(
        &target,
        options.ssh_config.as_deref(),
        &options.default_identities,
    );
    let (out_tx, mut out_rx) = mpsc::channel::<Bytes>(OUTPUT_QUEUE);
    let collect = tokio::spawn(async move {
        let mut text = String::new();
        while let Some(chunk) = out_rx.recv().await {
            text.push_str(&String::from_utf8_lossy(&chunk));
        }
        text.lines()
            .map(strip_ansi)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
    });
    let result = {
        let out = Output(out_tx);
        let (slot, _) = ConnSlot::new();
        let task = Task {
            target: &resolved,
            options: &options,
            prompter: &prompter,
            out: &out,
            slot: &slot,
        };
        // Dropping the connection right away logs out.
        task.connect().await.map(drop)
    };
    let log = collect.await.unwrap_or_default();
    result.map(|()| log)
}

/// Remove SGR color codes (`ESC [ … m`) from a status line.
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}
