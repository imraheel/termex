//! End-to-end tests against an in-process SSH server (no Docker or real sshd needed).
//!
//! The server accepts user `alice` with password `secret`, the keyboard-interactive code
//! `4242`, or the test's client key. Its "shell" greets, echoes input, reports window size
//! changes, exits with status 3 on `exit`, and drops the connection on `drop`.
//!
//! Unix only: the test server serves the local disk with Unix paths (and makes symlinks).
#![cfg(unix)]

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey, PublicKey};
use russh::server::{self, Auth, Msg, Response, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use termex_session::{ExitInfo, SpawnedSession};

use termex_ssh::{
    ConnectionRef, MemoryStore, PromptRequest, PromptResponse, Prompter, SecretStore, SshOptions,
    SshTarget, password_key, spawn_ssh,
};
use tokio::net::TcpListener;

const WAIT: Duration = Duration::from_secs(20);

// ---------------------------------------------------------------- server

#[derive(Clone)]
struct ServerSpec {
    host_key: PrivateKey,
    methods: Vec<MethodKind>,
    client_key: Option<PublicKey>,
    stats: Arc<ServerStats>,
    /// Allow `direct-tcpip` (port forwarding), as a jump host needs.
    forwarding: bool,
    /// Text sent before login (an SSH authentication banner).
    banner: Option<&'static str>,
    /// Keyboard-interactive works like single sign-on: instructions with a link and no
    /// questions, and the empty reply logs in (as if the user had logged in in the browser).
    sso: bool,
}

/// What the server saw, to check connection sharing.
#[derive(Default)]
struct ServerStats {
    connections: AtomicUsize,
    channels_closed: AtomicUsize,
    /// Ports this server forwarded `direct-tcpip` channels to (acting as a jump host).
    forwarded_to: Mutex<Vec<u16>>,
    /// Client connections that have fully ended.
    ended: AtomicUsize,
}

struct TestServer {
    spec: ServerSpec,
    /// Shell channels; data on other channels (forwarding) isn't for the fake shell.
    shells: std::collections::HashSet<ChannelId>,
    /// Channels not yet turned into a shell; one asking for `sftp` is wired to sftp-server.
    opened: std::collections::HashMap<ChannelId, Channel<Msg>>,
}

/// OpenSSH's SFTP server, if installed (macOS, most Linux distributions).
fn sftp_server() -> Option<&'static str> {
    [
        "/usr/libexec/sftp-server",
        "/usr/lib/openssh/sftp-server",
        "/usr/lib/ssh/sftp-server",
    ]
    .into_iter()
    .find(|p| Path::new(p).exists())
}

impl TestServer {
    /// Like OpenSSH: a wrong answer leaves every method available for another try
    /// (russh's default would drop the method that just failed).
    fn reject(&self) -> Auth {
        Auth::Reject {
            proceed_with_methods: Some(MethodSet::from(&self.spec.methods[..])),
            partial_success: false,
        }
    }
}

impl server::Handler for TestServer {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "alice" && password == "secret" {
            Auth::Accept
        } else {
            self.reject()
        })
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let ok = user == "alice"
            && self
                .spec
                .client_key
                .as_ref()
                .is_some_and(|k| k.key_data() == key.public_key.key_data());
        Ok(if ok { Auth::Accept } else { self.reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &mut self,
        user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if self.spec.sso {
            return Ok(match response {
                // Control characters, which the client must not pass on to the terminal.
                None => Auth::Partial {
                    name: "Single sign-on\x1b]0;pwned\x07".into(),
                    instructions:
                        "Open https://sso.example.test/device\x07 to log in.\n\x1b[2JCode: ABCD\n"
                            .into(),
                    prompts: Vec::new().into(),
                },
                Some(mut answers) => {
                    if user == "alice" && answers.next().is_none() {
                        Auth::Accept
                    } else {
                        self.reject()
                    }
                }
            });
        }
        match response {
            None => Ok(Auth::Partial {
                name: "Two-factor".into(),
                instructions: "Enter the code from your app".into(),
                prompts: vec![("Code: ".into(), false)].into(),
            }),
            Some(mut answers) => {
                let code = answers.next().unwrap_or_default();
                Ok(if user == "alice" && &code[..] == b"4242" {
                    Auth::Accept
                } else {
                    self.reject()
                })
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn authentication_banner(&mut self) -> Result<Option<String>, Self::Error> {
        Ok(self.spec.banner.map(String::from))
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: server::ChannelOpenHandle,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.spec.forwarding {
            reply
                .reject(russh::ChannelOpenFailure::AdministrativelyProhibited)
                .await;
            return Ok(());
        }
        let Ok(mut tcp) = tokio::net::TcpStream::connect((host, port as u16)).await else {
            reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
            return Ok(());
        };
        self.spec
            .stats
            .forwarded_to
            .lock()
            .unwrap()
            .push(port as u16);
        reply.accept().await;
        let (handle, id) = (session.handle(), channel.id());
        tokio::spawn(async move {
            let mut stream = channel.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut tcp).await;
            // Like sshd: the forwarded connection ended, so close the channel.
            let _ = handle.close(id).await;
        });
        Ok(())
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.shells.insert(channel.id());
        self.opened.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let (Some(chan), Some(server)) = (self.opened.remove(&channel), sftp_server()) else {
            session.channel_failure(channel)?;
            return Ok(());
        };
        if name != "sftp" {
            session.channel_failure(channel)?;
            return Ok(());
        }
        self.shells.remove(&channel);
        session.channel_success(channel)?;
        let mut child = tokio::process::Command::new(server)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("start sftp-server");
        let (mut stdin, mut stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (mut from_client, mut to_client) = tokio::io::split(chan.into_stream());
        tokio::spawn(async move {
            let up = async {
                let _ = tokio::io::copy(&mut from_client, &mut stdin).await;
                drop(stdin);
            };
            let down = async {
                let _ = tokio::io::copy(&mut stdout, &mut to_client).await;
                let _ = tokio::io::AsyncWriteExt::shutdown(&mut to_client).await;
            };
            tokio::join!(up, down);
            let _ = child.wait().await;
        });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn pty_request(
        &mut self,
        channel: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        // A shell: its input goes through `data` (an undrained Channel would hold it up).
        self.opened.remove(&channel);
        session.channel_success(channel)?;
        session.data(channel, format!("pty {term} {cols}x{rows}\r\n"))?;
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.opened.remove(&channel);
        session.channel_success(channel)?;
        session.data(channel, "welcome alice\r\n")?;
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.data(channel, format!("size {cols}x{rows}\r\n"))?;
        Ok(())
    }

    async fn channel_close(
        &mut self,
        _channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.spec
            .stats
            .channels_closed
            .fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.shells.contains(&channel) {
            return Ok(());
        }
        match data {
            b"exit\r" => {
                session.exit_status_request(channel, 3)?;
                session.eof(channel)?;
                session.close(channel)?;
            }
            // Simulate a dead connection: the server-side session ends abruptly.
            b"drop\r" => return Err(russh::Error::Disconnect),
            _ => {
                let mut echo = b"echo:".to_vec();
                echo.extend_from_slice(data);
                session.data(channel, echo)?;
            }
        }
        Ok(())
    }
}

/// Start a one-connection-at-a-time server on a random port; returns the port.
async fn start_server(spec: ServerSpec) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = Arc::new(server::Config {
        keys: vec![spec.host_key.clone()],
        methods: MethodSet::from(&spec.methods[..]),
        auth_rejection_time: Duration::from_millis(10),
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                return;
            };
            spec.stats.connections.fetch_add(1, Ordering::SeqCst);
            let handler = TestServer {
                spec: spec.clone(),
                shells: Default::default(),
                opened: Default::default(),
            };
            let config = config.clone();
            let stats = spec.stats.clone();
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, socket, handler).await {
                    let _ = session.await;
                }
                stats.ended.fetch_add(1, Ordering::SeqCst);
            });
        }
    });
    port
}

fn new_key() -> PrivateKey {
    PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
}

fn spec(methods: &[MethodKind]) -> ServerSpec {
    ServerSpec {
        host_key: new_key(),
        methods: methods.to_vec(),
        client_key: None,
        stats: Arc::default(),
        forwarding: true,
        banner: None,
        sso: false,
    }
}

// ---------------------------------------------------------------- client helpers

/// A prompter that answers from a script and records every request.
#[derive(Clone)]
struct Script {
    asked: Arc<Mutex<Vec<PromptRequest>>>,
}

impl Script {
    fn new(
        answer: impl Fn(&PromptRequest, usize) -> PromptResponse + Send + Sync + 'static,
    ) -> (Self, Prompter) {
        let asked: Arc<Mutex<Vec<PromptRequest>>> = Arc::default();
        let log = asked.clone();
        let answer = Arc::new(answer);
        let prompter: Prompter = Arc::new(move |req| {
            let mut log = log.lock().unwrap();
            let n = log.len();
            let response = answer(&req, n);
            log.push(req);
            Box::pin(async move { response })
        });
        (Self { asked }, prompter)
    }

    fn kinds(&self) -> Vec<&'static str> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(|r| match r {
                PromptRequest::HostKeyUnknown { .. } => "host-unknown",
                PromptRequest::HostKeyChanged { .. } => "host-changed",
                PromptRequest::Password { .. } => "password",
                PromptRequest::Passphrase { .. } => "passphrase",
                PromptRequest::KeyboardInteractive { .. } => "keyboard",
            })
            .collect()
    }
}

/// Accept unknown host keys (saving them) and answer password prompts with `password`.
fn trusting(password: &'static str) -> (Script, Prompter) {
    Script::new(move |req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: true },
        PromptRequest::Password { .. } => PromptResponse::Secret {
            value: password.into(),
            save: false,
        },
        _ => PromptResponse::Cancel,
    })
}

fn options(dir: &Path) -> SshOptions {
    SshOptions {
        use_agent: false,
        ssh_config: None,
        default_identities: Vec::new(),
        cols: 100,
        rows: 30,
        ..SshOptions::from_home(dir)
    }
}

fn target(port: u16) -> SshTarget {
    SshTarget::parse(&format!("alice@127.0.0.1:{port}")).unwrap()
}

struct Client {
    session: SpawnedSession,
    connection: ConnectionRef,
    seen: String,
}

impl Client {
    fn connect(port: u16, opts: SshOptions, prompter: Prompter) -> Self {
        Self::spawn(port, opts, prompter, None)
    }

    fn spawn(
        port: u16,
        opts: SshOptions,
        prompter: Prompter,
        reuse: Option<ConnectionRef>,
    ) -> Self {
        let spawned = spawn_ssh(target(port), opts, prompter, reuse);
        Self {
            session: spawned.session,
            connection: spawned.connection,
            seen: String::new(),
        }
    }

    /// Read output until `needle` appears; panics with everything seen on timeout or EOF.
    async fn expect(&mut self, needle: &str) {
        let deadline = tokio::time::Instant::now() + WAIT;
        while !self.seen.contains(needle) {
            match tokio::time::timeout_at(deadline, self.session.output.recv()).await {
                Ok(Some(chunk)) => self.seen.push_str(&String::from_utf8_lossy(&chunk)),
                Ok(None) => panic!("output ended before {needle:?}; saw:\n{}", self.seen),
                Err(_) => panic!("timed out waiting for {needle:?}; saw:\n{}", self.seen),
            }
        }
    }

    async fn exit(mut self) -> (ExitInfo, String) {
        // Drain output so the session task never blocks on a full queue.
        let drain = tokio::spawn(async move {
            let mut rest = self.seen;
            while let Some(chunk) = self.session.output.recv().await {
                rest.push_str(&String::from_utf8_lossy(&chunk));
            }
            rest
        });
        let info = tokio::time::timeout(WAIT, self.session.exit)
            .await
            .expect("exit timed out")
            .unwrap();
        let seen = tokio::time::timeout(WAIT, drain)
            .await
            .expect("output never closed")
            .unwrap();
        (info, seen)
    }
}

fn known_hosts_line(port: u16, key: &PublicKey) -> String {
    format!("[127.0.0.1]:{port} {}\n", key.to_openssh().unwrap())
}

// ---------------------------------------------------------------- tests

#[tokio::test(flavor = "multi_thread")]
async fn password_login_shell_and_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (script, prompter) = trusting("secret");

    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("Authenticated as alice on 127.0.0.1 (password)")
        .await;
    c.expect("pty xterm-256color 100x30").await;
    c.expect("welcome alice").await;

    c.session.backend.write(b"ls\r".to_vec()).unwrap();
    c.expect("echo:ls").await;
    c.session.backend.resize(120, 40).unwrap();
    c.expect("size 120x40").await;
    assert_eq!(
        c.session.backend.info().title.as_deref(),
        Some("alice@127.0.0.1")
    );

    c.session.backend.write(b"exit\r".to_vec()).unwrap();
    let (info, _) = c.exit().await;
    assert_eq!(info.code, Some(3));
    assert_eq!(info.message, None);
    assert_eq!(script.kinds(), ["host-unknown", "password"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_host_key_is_trusted_next_time() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;

    let (first, prompter) = trusting("secret");
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("welcome alice").await;
    c.session.backend.close();
    c.exit().await;
    assert_eq!(first.kinds(), ["host-unknown", "password"]);
    let saved = std::fs::read_to_string(dir.path().join(".ssh/known_hosts")).unwrap();
    // (russh starts a new file with a blank line; OpenSSH ignores it.)
    assert!(
        saved
            .trim_start()
            .starts_with(&format!("[127.0.0.1]:{port} ssh-ed25519 ")),
        "{saved}"
    );

    let (second, prompter) = trusting("secret");
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("welcome alice").await;
    assert_eq!(
        second.kinds(),
        ["password"],
        "host key should not be asked again"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_once_does_not_save() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (_, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        _ => PromptResponse::Secret {
            value: "secret".into(),
            save: false,
        },
    });
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("welcome alice").await;
    assert!(!dir.path().join(".ssh/known_hosts").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn declined_host_key_stops() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (script, prompter) = Script::new(|_, _| PromptResponse::Cancel);
    let (info, seen) = Client::connect(port, options(dir.path()), prompter)
        .exit()
        .await;
    assert_eq!(
        info.message.as_deref(),
        Some("Host key not accepted. Connection closed.")
    );
    assert!(seen.contains("Host key not accepted"), "{seen}");
    assert_eq!(script.kinds(), ["host-unknown"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_host_key_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let ssh_dir = dir.path().join(".ssh");
    std::fs::create_dir_all(&ssh_dir).unwrap();
    // known_hosts has a different ed25519 key for this host:port.
    std::fs::write(
        ssh_dir.join("known_hosts"),
        known_hosts_line(port, new_key().public_key()),
    )
    .unwrap();

    // Even a prompter that "accepts everything" cannot override a changed key.
    let (script, prompter) = Script::new(|_, _| PromptResponse::AcceptHostKey { save: true });
    let (info, _) = Client::connect(port, options(dir.path()), prompter)
        .exit()
        .await;
    let msg = info.message.unwrap();
    assert!(msg.contains("has CHANGED"), "{msg}");
    assert!(
        msg.contains(&format!("ssh-keygen -R '[127.0.0.1]:{port}'")),
        "{msg}"
    );
    assert_eq!(script.kinds(), ["host-changed"]);
    let after = std::fs::read_to_string(ssh_dir.join("known_hosts")).unwrap();
    assert_eq!(after.lines().count(), 1, "known_hosts must not be modified");
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_password_retries_then_fails() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (script, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        _ => PromptResponse::Secret {
            value: "nope".into(),
            save: false,
        },
    });
    let (info, _) = Client::connect(port, options(dir.path()), prompter)
        .exit()
        .await;
    let msg = info.message.unwrap();
    assert!(
        msg.contains("authentication failed (tried: password)"),
        "{msg}"
    );
    let attempts: Vec<u32> = script
        .asked
        .lock()
        .unwrap()
        .iter()
        .filter_map(|r| match r {
            PromptRequest::Password { attempt, .. } => Some(*attempt),
            _ => None,
        })
        .collect();
    assert_eq!(attempts, [1, 2, 3]);
}

#[tokio::test(flavor = "multi_thread")]
async fn second_password_attempt_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (_, prompter) = Script::new(|req, n| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        _ if n == 1 => PromptResponse::Secret {
            value: "typo".into(),
            save: false,
        },
        _ => PromptResponse::Secret {
            value: "secret".into(),
            save: false,
        },
    });
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("welcome alice").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelled_password_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (_, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        _ => PromptResponse::Cancel,
    });
    let (info, _) = Client::connect(port, options(dir.path()), prompter)
        .exit()
        .await;
    assert_eq!(info.message.as_deref(), Some("Authentication cancelled."));
}

#[tokio::test(flavor = "multi_thread")]
async fn key_file_login() {
    let dir = tempfile::tempdir().unwrap();
    let client_key = new_key();
    let key_path = dir.path().join("id_test");
    std::fs::write(&key_path, client_key.to_openssh(LineEnding::LF).unwrap()).unwrap();
    let port = start_server(ServerSpec {
        client_key: Some(client_key.public_key().clone()),
        ..spec(&[MethodKind::PublicKey, MethodKind::Password])
    })
    .await;

    let (script, prompter) = trusting("unused");
    let opts = SshOptions {
        default_identities: vec![dir.path().join("missing_key"), key_path],
        ..options(dir.path())
    };
    let mut c = Client::connect(port, opts, prompter);
    c.expect("Authenticated as alice on 127.0.0.1 (publickey)")
        .await;
    c.expect("welcome alice").await;
    assert_eq!(
        script.kinds(),
        ["host-unknown"],
        "no password should be asked"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_key_falls_back_to_password() {
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("id_other");
    std::fs::write(&key_path, new_key().to_openssh(LineEnding::LF).unwrap()).unwrap();
    let port = start_server(ServerSpec {
        client_key: Some(new_key().public_key().clone()),
        ..spec(&[MethodKind::PublicKey, MethodKind::Password])
    })
    .await;
    let (script, prompter) = trusting("secret");
    let opts = SshOptions {
        default_identities: vec![key_path],
        ..options(dir.path())
    };
    let mut c = Client::connect(port, opts, prompter);
    c.expect("Authenticated as alice on 127.0.0.1 (password)")
        .await;
    assert_eq!(script.kinds(), ["host-unknown", "password"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn encrypted_key_asks_for_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    let client_key = new_key();
    let key_path = dir.path().join("id_locked");
    let locked = client_key.encrypt(&mut rand::rng(), "hunter2").unwrap();
    std::fs::write(&key_path, locked.to_openssh(LineEnding::LF).unwrap()).unwrap();
    let port = start_server(ServerSpec {
        client_key: Some(client_key.public_key().clone()),
        ..spec(&[MethodKind::PublicKey])
    })
    .await;

    let (script, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        PromptRequest::Passphrase { attempt: 1, .. } => PromptResponse::Secret {
            value: "wrong".into(),
            save: false,
        },
        _ => PromptResponse::Secret {
            value: "hunter2".into(),
            save: false,
        },
    });
    let opts = SshOptions {
        default_identities: vec![key_path.clone()],
        ..options(dir.path())
    };
    let mut c = Client::connect(port, opts, prompter);
    c.expect("Authenticated as alice on 127.0.0.1 (publickey)")
        .await;
    assert_eq!(script.kinds(), ["host-unknown", "passphrase", "passphrase"]);
    let asked = script.asked.lock().unwrap();
    let PromptRequest::Passphrase {
        key_path: shown, ..
    } = &asked[1]
    else {
        unreachable!()
    };
    assert_eq!(Path::new(shown), key_path);
}

#[tokio::test(flavor = "multi_thread")]
async fn keyboard_interactive_code() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::KeyboardInteractive])).await;
    let (script, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        PromptRequest::KeyboardInteractive { prompts, .. } => {
            assert_eq!(prompts.len(), 1);
            assert_eq!(prompts[0].text, "Code: ");
            assert!(!prompts[0].echo);
            PromptResponse::Answers {
                values: vec!["4242".into()],
                save: false,
            }
        }
        _ => PromptResponse::Cancel,
    });
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("Authenticated as alice on 127.0.0.1 (keyboard-interactive)")
        .await;
    c.expect("welcome alice").await;
    assert_eq!(script.kinds(), ["host-unknown", "keyboard"]);
}

/// Single sign-on: the server sends a link to log in with and no questions. The link is shown
/// in the terminal without its control characters, no dialog opens, and the login completes.
#[tokio::test(flavor = "multi_thread")]
async fn keyboard_interactive_instructions_without_questions() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(ServerSpec {
        sso: true,
        ..spec(&[MethodKind::KeyboardInteractive])
    })
    .await;
    let (script, prompter) = trusting("unused");
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("Authenticated as alice on 127.0.0.1 (keyboard-interactive)")
        .await;
    assert!(
        c.seen.contains(
            "\x1b[1mSingle sign-on]0;pwned\x1b[0m\r\n\
             Open https://sso.example.test/device to log in.\r\n[2JCode: ABCD\r\n"
        ),
        "{}",
        c.seen
    );
    assert!(c.seen.contains("a link to open it in your browser."));
    assert_eq!(script.kinds(), ["host-unknown"]);
}

/// The banner is printed before login, for the target and for each jump host.
#[tokio::test(flavor = "multi_thread")]
async fn banners_are_shown_for_every_hop() {
    let dir = tempfile::tempdir().unwrap();
    let bastion_port = start_server(ServerSpec {
        banner: Some("Bastion: authorized use only.\r\n\x1b[31m"),
        ..spec(&[MethodKind::Password])
    })
    .await;
    let target_port = start_server(ServerSpec {
        banner: Some("Welcome to the target\n"),
        sso: true,
        ..spec(&[MethodKind::KeyboardInteractive])
    })
    .await;
    let (_, prompter) = trusting("secret");
    let mut c = spawn_via(
        via(&[bastion_port], target_port),
        options(dir.path()),
        prompter,
    );
    c.expect("welcome alice").await;
    let seen = c.seen.clone();
    let order = [
        "Bastion: authorized use only.\r\n",
        "Authenticated as alice on 127.0.0.1 (password)",
        "Welcome to the target\r\n",
        "Open https://sso.example.test/device",
        "Authenticated as alice on 127.0.0.1 (keyboard-interactive)",
    ];
    let mut from = 0;
    for needle in order {
        let at = seen[from..]
            .find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing or out of order in:\n{seen}"));
        from += at + needle.len();
    }
    assert!(!seen.contains("\x1b[31m"), "{seen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn close_ends_session() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (_, prompter) = trusting("secret");
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("welcome alice").await;
    c.session.backend.close();
    let (_info, _) = c.exit().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_connection_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let (_, prompter) = trusting("secret");
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("welcome alice").await;
    c.session.backend.write(b"drop\r".to_vec()).unwrap();
    let (info, _) = c.exit().await;
    assert_eq!(info.code, None);
    assert_eq!(
        info.message.as_deref(),
        Some("Connection to 127.0.0.1 lost.")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn connection_refused() {
    let dir = tempfile::tempdir().unwrap();
    // Bind then drop to get a port that is almost certainly closed.
    let port = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (script, prompter) = trusting("secret");
    let (info, seen) = Client::connect(port, options(dir.path()), prompter)
        .exit()
        .await;
    let msg = info.message.unwrap();
    assert!(
        msg.starts_with(&format!("Could not connect to 127.0.0.1:{port}")),
        "{msg}"
    );
    assert!(seen.contains("Connecting to 127.0.0.1"), "{seen}");
    assert!(script.kinds().is_empty());
}

// ---------------------------------------------------------------- shared connections

async fn wait_until(what: &str, cond: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !cond() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn split_pane_reuses_connection_without_login() {
    let dir = tempfile::tempdir().unwrap();
    let server = spec(&[MethodKind::Password]);
    let stats = server.stats.clone();
    let port = start_server(server).await;

    let (first_prompts, prompter) = trusting("secret");
    let mut first = Client::connect(port, options(dir.path()), prompter);
    first.expect("welcome alice").await;

    let (second_prompts, prompter) = trusting("secret");
    let mut second = Client::spawn(
        port,
        options(dir.path()),
        prompter,
        Some(first.connection.clone()),
    );
    second
        .expect("Opening a new shell on the connection to alice@127.0.0.1")
        .await;
    second.expect("welcome alice").await;
    assert!(
        second_prompts.kinds().is_empty(),
        "no host key or password prompt"
    );
    assert_eq!(first_prompts.kinds(), ["host-unknown", "password"]);
    assert_eq!(stats.connections.load(Ordering::SeqCst), 1);

    // Both shells work independently.
    second.session.backend.write(b"two\r".to_vec()).unwrap();
    second.expect("echo:two").await;
    first.session.backend.write(b"one\r".to_vec()).unwrap();
    first.expect("echo:one").await;
    assert!(!second.seen.contains("echo:one"));

    // Closing the first pane closes only its shell; the second keeps working.
    first.session.backend.close();
    let (info, _) = first.exit().await;
    assert_eq!((info.code, info.message), (None, None));
    wait_until("first channel closed", || {
        stats.channels_closed.load(Ordering::SeqCst) == 1
    })
    .await;
    second.session.backend.write(b"still\r".to_vec()).unwrap();
    second.expect("echo:still").await;

    // A third pane can share via the second, even though the first (which logged in) is gone.
    let (third_prompts, prompter) = trusting("secret");
    let mut third = Client::spawn(
        port,
        options(dir.path()),
        prompter,
        Some(second.connection.clone()),
    );
    third.expect("welcome alice").await;
    assert!(third_prompts.kinds().is_empty());
    assert_eq!(stats.connections.load(Ordering::SeqCst), 1);

    // `exit` in one shared shell leaves the other running.
    third.session.backend.write(b"exit\r".to_vec()).unwrap();
    assert_eq!(third.exit().await.0.code, Some(3));
    second.session.backend.write(b"last\r".to_vec()).unwrap();
    second.expect("echo:last").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reuse_waits_for_login_in_progress() {
    let dir = tempfile::tempdir().unwrap();
    let server = spec(&[MethodKind::Password]);
    let stats = server.stats.clone();
    let port = start_server(server).await;

    // The first pane is still at the password prompt when the split is opened.
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    let (_, prompter) = Script::new(move |req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        _ => {
            release_rx.lock().unwrap().recv().unwrap();
            PromptResponse::Secret {
                value: "secret".into(),
                save: false,
            }
        }
    });
    let first = Client::connect(port, options(dir.path()), prompter.clone());
    let (second_prompts, second_prompter) = trusting("secret");
    let mut second = Client::spawn(
        port,
        options(dir.path()),
        second_prompter,
        Some(first.connection.clone()),
    );
    let mut first = first;
    tokio::task::spawn_blocking(move || {
        std::thread::sleep(Duration::from_millis(200));
        release_tx.send(()).unwrap();
    });
    first.expect("welcome alice").await;
    second.expect("welcome alice").await;
    assert!(second_prompts.kinds().is_empty());
    assert_eq!(stats.connections.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn reuse_falls_back_to_own_login_when_source_failed() {
    let dir = tempfile::tempdir().unwrap();
    let server = spec(&[MethodKind::Password]);
    let stats = server.stats.clone();
    let port = start_server(server).await;

    let (_, cancel) = Script::new(|_, _| PromptResponse::Cancel);
    let first = Client::connect(port, options(dir.path()), cancel);
    let reuse = first.connection.clone();
    let (info, _) = first.exit().await;
    assert!(info.message.is_some());

    let (prompts, prompter) = trusting("secret");
    let mut second = Client::spawn(port, options(dir.path()), prompter, Some(reuse));
    second.expect("welcome alice").await;
    assert_eq!(prompts.kinds(), ["host-unknown", "password"]);
    assert_eq!(stats.connections.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn last_pane_closing_disconnects() {
    let dir = tempfile::tempdir().unwrap();
    let server = spec(&[MethodKind::Password]);
    let port = start_server(server).await;
    let (_, prompter) = trusting("secret");
    let mut c = Client::connect(port, options(dir.path()), prompter);
    c.expect("welcome alice").await;
    let reuse = c.connection.clone();
    c.session.backend.close();
    c.exit().await;
    // Nothing holds the connection any more: a new pane must log in itself.
    let (prompts, prompter) = trusting("secret");
    let mut again = Client::spawn(port, options(dir.path()), prompter, Some(reuse));
    again.expect("welcome alice").await;
    // (The host key was saved by the first login.)
    assert_eq!(prompts.kinds(), ["password"]);
}

// ---------------------------------------------------------------- jump hosts

fn via(jumps: &[u16], port: u16) -> SshTarget {
    SshTarget {
        jump: Some(
            jumps
                .iter()
                .map(|p| SshTarget::parse(&format!("alice@127.0.0.1:{p}")).unwrap())
                .collect(),
        ),
        ..target(port)
    }
}

fn spawn_via(target: SshTarget, opts: SshOptions, prompter: Prompter) -> Client {
    let spawned = spawn_ssh(target, opts, prompter, None);
    Client {
        session: spawned.session,
        connection: spawned.connection,
        seen: String::new(),
    }
}

fn host_key_ports(script: &Script) -> Vec<u16> {
    script
        .asked
        .lock()
        .unwrap()
        .iter()
        .filter_map(|r| match r {
            PromptRequest::HostKeyUnknown { port, .. } => Some(*port),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_through_a_jump_host() {
    let dir = tempfile::tempdir().unwrap();
    let bastion = spec(&[MethodKind::Password]);
    let bastion_stats = bastion.stats.clone();
    let bastion_port = start_server(bastion).await;
    let inner = spec(&[MethodKind::Password]);
    let inner_stats = inner.stats.clone();
    let inner_port = start_server(inner).await;

    let (script, prompter) = trusting("secret");
    let mut c = spawn_via(
        via(&[bastion_port], inner_port),
        options(dir.path()),
        prompter,
    );
    c.expect("through the jump host").await;
    c.expect("welcome alice").await;
    assert_eq!(
        c.session.backend.info().title.as_deref(),
        Some("alice@127.0.0.1 via 127.0.0.1")
    );
    c.session.backend.write(b"hi\r".to_vec()).unwrap();
    c.expect("echo:hi").await;

    // Each hop has its own host key check and login, bastion first.
    assert_eq!(host_key_ports(&script), [bastion_port, inner_port]);
    assert_eq!(
        script.kinds(),
        ["host-unknown", "password", "host-unknown", "password"]
    );
    assert_eq!(*bastion_stats.forwarded_to.lock().unwrap(), [inner_port]);
    assert_eq!(inner_stats.connections.load(Ordering::SeqCst), 1);

    c.session.backend.write(b"exit\r".to_vec()).unwrap();
    assert_eq!(c.exit().await.0.code, Some(3));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_hop_chain() {
    let dir = tempfile::tempdir().unwrap();
    let first = spec(&[MethodKind::Password]);
    let first_stats = first.stats.clone();
    let first_port = start_server(first).await;
    let second = spec(&[MethodKind::Password]);
    let second_stats = second.stats.clone();
    let second_port = start_server(second).await;
    let target_port = start_server(spec(&[MethodKind::Password])).await;

    let (script, prompter) = trusting("secret");
    let mut c = spawn_via(
        via(&[first_port, second_port], target_port),
        options(dir.path()),
        prompter,
    );
    c.expect("jump host 2 of 2").await;
    c.expect("welcome alice").await;
    assert_eq!(
        host_key_ports(&script),
        [first_port, second_port, target_port]
    );
    // The first hop only forwards to the second; the second forwards to the target.
    assert_eq!(*first_stats.forwarded_to.lock().unwrap(), [second_port]);
    assert_eq!(*second_stats.forwarded_to.lock().unwrap(), [target_port]);
}

#[tokio::test(flavor = "multi_thread")]
async fn sessions_share_the_jump_host_connection() {
    let dir = tempfile::tempdir().unwrap();
    let bastion = spec(&[MethodKind::Password]);
    let bastion_stats = bastion.stats.clone();
    let bastion_port = start_server(bastion).await;
    let a_port = start_server(spec(&[MethodKind::Password])).await;
    let b_port = start_server(spec(&[MethodKind::Password])).await;
    let opts = options(dir.path()); // same pool for both sessions

    let (first, prompter) = trusting("secret");
    let mut a = spawn_via(via(&[bastion_port], a_port), opts.clone(), prompter.clone());
    // Started while the first is still logging in to the bastion: waits and shares it.
    let (second, prompter2) = trusting("secret");
    let mut b = spawn_via(via(&[bastion_port], b_port), opts.clone(), prompter2);
    a.expect("welcome alice").await;
    b.expect("welcome alice").await;

    assert_eq!(bastion_stats.connections.load(Ordering::SeqCst), 1);
    let bastion_logins = |s: &Script| {
        host_key_ports(s)
            .iter()
            .filter(|p| **p == bastion_port)
            .count()
    };
    assert_eq!(
        bastion_logins(&first) + bastion_logins(&second),
        1,
        "bastion asked once"
    );

    // Closing one session keeps the shared bastion connection for the other.
    a.session.backend.close();
    a.exit().await;
    b.session.backend.write(b"ok\r".to_vec()).unwrap();
    b.expect("echo:ok").await;

    // Once nobody uses it, the bastion connection closes; the next session logs in again.
    b.session.backend.close();
    b.exit().await;
    wait_until("bastion connection closed", || {
        bastion_stats.ended.load(Ordering::SeqCst) == 1
    })
    .await;
    let (_, prompter3) = trusting("secret");
    let mut c = spawn_via(via(&[bastion_port], a_port), opts, prompter3);
    c.expect("welcome alice").await;
    assert_eq!(bastion_stats.connections.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn jump_host_refusing_forwarding_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let bastion_port = start_server(ServerSpec {
        forwarding: false,
        ..spec(&[MethodKind::Password])
    })
    .await;
    let target_port = start_server(spec(&[MethodKind::Password])).await;
    let (_, prompter) = trusting("secret");
    let (info, _) = spawn_via(
        via(&[bastion_port], target_port),
        options(dir.path()),
        prompter,
    )
    .exit()
    .await;
    let msg = info.message.unwrap();
    assert!(
        msg.starts_with(&format!(
            "The jump host could not connect to 127.0.0.1:{target_port}"
        )),
        "{msg}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn jump_host_login_failure_names_the_hop() {
    let dir = tempfile::tempdir().unwrap();
    let bastion_port = start_server(spec(&[MethodKind::Password])).await;
    let target_port = start_server(spec(&[MethodKind::Password])).await;
    let (_, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: false },
        _ => PromptResponse::Cancel,
    });
    let (info, _) = spawn_via(
        via(&[bastion_port], target_port),
        options(dir.path()),
        prompter,
    )
    .exit()
    .await;
    assert_eq!(
        info.message.as_deref(),
        Some("Jump host 127.0.0.1: Authentication cancelled.")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn chosen_auth_method_skips_others() {
    let dir = tempfile::tempdir().unwrap();
    let client_key = new_key();
    let key_path = dir.path().join("id_test");
    std::fs::write(&key_path, client_key.to_openssh(LineEnding::LF).unwrap()).unwrap();
    let port = start_server(ServerSpec {
        client_key: Some(client_key.public_key().clone()),
        ..spec(&[MethodKind::PublicKey, MethodKind::Password])
    })
    .await;
    let opts = SshOptions {
        default_identities: vec![key_path],
        ..options(dir.path())
    };
    // The key would work, but the profile says "password".
    let (script, prompter) = trusting("secret");
    let target = SshTarget {
        auth: termex_ssh::AuthMethod::Password,
        ..target(port)
    };
    let mut c = spawn_via(target, opts, prompter);
    c.expect("Authenticated as alice on 127.0.0.1 (password)")
        .await;
    assert_eq!(script.kinds(), ["host-unknown", "password"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_connection_logs_in_without_a_shell() {
    let dir = tempfile::tempdir().unwrap();
    let bastion_port = start_server(spec(&[MethodKind::Password])).await;
    let server = spec(&[MethodKind::Password]);
    let stats = server.stats.clone();
    let port = start_server(server).await;
    let (_, prompter) = trusting("secret");
    let log =
        termex_ssh::test_connection(via(&[bastion_port], port), options(dir.path()), prompter)
            .await
            .unwrap();
    assert!(
        log.last()
            .unwrap()
            .starts_with("Authenticated as alice on 127.0.0.1"),
        "{log:?}"
    );
    assert!(log.iter().all(|l| !l.contains('\x1b')), "{log:?}");
    wait_until("logged out", || stats.ended.load(Ordering::SeqCst) == 1).await;

    let (_, prompter) = trusting("wrong");
    let err = termex_ssh::test_connection(target(port), options(dir.path()), prompter)
        .await
        .unwrap_err();
    assert!(err.contains("authentication failed"), "{err}");
}

// ---------------------------------------------------------------- saved passwords

fn with_store(dir: &Path, store: &Arc<MemoryStore>) -> SshOptions {
    SshOptions {
        secrets: store.clone(),
        can_save_secrets: true,
        ..options(dir)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_password_logs_in_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let store = Arc::new(MemoryStore::default());
    store
        .set(&password_key("alice", "127.0.0.1", port), "secret")
        .unwrap();
    let (script, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: true },
        _ => PromptResponse::Cancel,
    });
    let mut c = Client::connect(port, with_store(dir.path(), &store), prompter);
    c.expect("welcome alice").await;
    assert!(c.seen.contains("(saved password)"), "{}", c.seen);
    assert_eq!(script.kinds(), ["host-unknown"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn password_is_saved_only_when_asked() {
    for save in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let port = start_server(spec(&[MethodKind::Password])).await;
        let store = Arc::new(MemoryStore::default());
        let (script, prompter) = Script::new(move |req, _| match req {
            PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: true },
            _ => PromptResponse::Secret {
                value: "secret".into(),
                save,
            },
        });
        let mut c = Client::connect(port, with_store(dir.path(), &store), prompter);
        c.expect("welcome alice").await;
        let saved = store
            .get(&password_key("alice", "127.0.0.1", port))
            .unwrap();
        assert_eq!(saved.as_deref(), save.then_some("secret"));
        let asked = script.asked.lock().unwrap();
        assert!(asked.iter().any(|r| matches!(
            r,
            PromptRequest::Password {
                can_save: true,
                saved_rejected: false,
                ..
            }
        )));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rejected_saved_password_asks_and_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::Password])).await;
    let store = Arc::new(MemoryStore::default());
    let key = password_key("alice", "127.0.0.1", port);
    store.set(&key, "old-password").unwrap();
    let (script, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: true },
        _ => PromptResponse::Secret {
            value: "secret".into(),
            save: true,
        },
    });
    let mut c = Client::connect(port, with_store(dir.path(), &store), prompter);
    c.expect("welcome alice").await;
    assert_eq!(store.get(&key).unwrap().as_deref(), Some("secret"));
    let asked = script.asked.lock().unwrap();
    assert!(
        asked.iter().any(|r| matches!(
            r,
            PromptRequest::Password {
                saved_rejected: true,
                attempt: 1,
                ..
            }
        )),
        "{asked:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_password_is_not_sent_as_a_one_time_code() {
    let dir = tempfile::tempdir().unwrap();
    let port = start_server(spec(&[MethodKind::KeyboardInteractive])).await;
    let store = Arc::new(MemoryStore::default());
    store
        .set(&password_key("alice", "127.0.0.1", port), "secret")
        .unwrap();
    let (script, prompter) = Script::new(|req, _| match req {
        PromptRequest::HostKeyUnknown { .. } => PromptResponse::AcceptHostKey { save: true },
        _ => PromptResponse::Answers {
            values: vec!["4242".into()],
            save: false,
        },
    });
    let mut c = Client::connect(port, with_store(dir.path(), &store), prompter);
    c.expect("welcome alice").await;
    let asked = script.asked.lock().unwrap();
    assert!(
        asked.iter().any(|r| matches!(
            r,
            PromptRequest::KeyboardInteractive {
                can_save: false,
                ..
            }
        )),
        "{asked:?}"
    );
}

// ---------------------------------------------------------------- sftp

mod sftp {
    use super::*;
    use std::sync::atomic::Ordering;
    use termex_ssh::sftp::{EntryKind, Sftp, SftpFailure, Transfer};

    async fn open() -> Option<(Client, Sftp, tempfile::TempDir)> {
        sftp_server()?;
        let port = start_server(spec(&[MethodKind::Password])).await;
        let dir = tempfile::tempdir().unwrap();
        let (_, prompter) = trusting("secret");
        let mut client = Client::connect(port, options(dir.path()), prompter);
        client.expect("welcome alice").await;
        let sftp = tokio::time::timeout(WAIT, Sftp::open(client.connection.clone()))
            .await
            .expect("sftp open timed out")
            .expect("sftp open");
        Some((client, sftp, dir))
    }

    fn pattern(len: usize, seed: u8) -> Vec<u8> {
        (0..len)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
            .collect()
    }

    #[tokio::test]
    async fn browse_change_and_transfer() {
        let Some((client, sftp, dir)) = open().await else {
            eprintln!("no sftp-server installed; skipping");
            return;
        };
        // The "remote" side is this machine, seen through sftp-server.
        let remote = dir.path().join("remote");
        std::fs::create_dir(&remote).unwrap();
        let remote = sftp.realpath(remote.to_str().unwrap()).await.unwrap();

        // A folder with a big file (not a multiple of the chunk size), an empty file, a
        // nested folder and a link to a file.
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("nested/deeper")).unwrap();
        let big = pattern(3 * 1024 * 1024 + 777, 7);
        std::fs::write(src.join("big.bin"), &big).unwrap();
        std::fs::write(src.join("empty.txt"), b"").unwrap();
        std::fs::write(src.join("nested/deeper/note.txt"), b"hello").unwrap();
        std::os::unix::fs::symlink(src.join("empty.txt"), src.join("link.txt")).unwrap();

        let up = Transfer::default();
        let target = format!("{remote}/project");
        sftp.upload(&src, &target, &up).await.unwrap();
        assert_eq!(up.done.load(Ordering::Relaxed), big.len() as u64 + 5);
        assert_eq!(up.total.load(Ordering::Relaxed), big.len() as u64 + 5);

        // Listing: folders first, then files by name; links to files are uploaded as files.
        let names: Vec<_> = sftp
            .list(&target)
            .await
            .unwrap()
            .into_iter()
            .map(|e| (e.name, e.kind))
            .collect();
        assert_eq!(
            names,
            [
                ("nested".to_owned(), EntryKind::Dir),
                ("big.bin".to_owned(), EntryKind::File),
                ("empty.txt".to_owned(), EntryKind::File),
                ("link.txt".to_owned(), EntryKind::File),
            ]
        );
        assert_eq!(std::fs::read(format!("{target}/big.bin")).unwrap(), big);

        // Download the folder back and compare.
        let back = dir.path().join("back");
        let down = Transfer::default();
        sftp.download(&target, &back, &down).await.unwrap();
        assert_eq!(std::fs::read(back.join("big.bin")).unwrap(), big);
        assert_eq!(
            std::fs::read(back.join("nested/deeper/note.txt")).unwrap(),
            b"hello"
        );
        assert_eq!(std::fs::read(back.join("empty.txt")).unwrap(), b"");
        assert_eq!(down.done.load(Ordering::Relaxed), big.len() as u64 + 5);

        // A single file, to an exact path.
        let one = dir.path().join("one.txt");
        sftp.download(
            &format!("{target}/nested/deeper/note.txt"),
            &one,
            &Transfer::default(),
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&one).unwrap(), b"hello");

        // mkdir, rename (refusing to overwrite), chmod, recursive delete.
        sftp.mkdir(&format!("{remote}/made")).await.unwrap();
        let err = sftp
            .rename(&format!("{remote}/made"), &target)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
        sftp.rename(&format!("{remote}/made"), &format!("{remote}/renamed"))
            .await
            .unwrap();
        sftp.chmod(&format!("{target}/big.bin"), 0o600)
            .await
            .unwrap();
        let entry = sftp
            .stat(&format!("{target}/big.bin"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(entry.mode, Some(0o600));
        sftp.remove(&target).await.unwrap();
        assert!(sftp.stat(&target).await.unwrap().is_none());
        let left: Vec<_> = sftp
            .list(&remote)
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(left, ["renamed"]);

        // Errors read like errors.
        let err = sftp.list(&format!("{remote}/missing")).await.unwrap_err();
        assert!(err.to_string().contains("No such file"), "{err}");

        sftp.close();
        client.session.backend.write(b"exit\r".to_vec()).unwrap();
        client.exit().await;
    }

    #[tokio::test]
    async fn cancelled_transfers_leave_nothing_behind() {
        let Some((client, sftp, dir)) = open().await else {
            return;
        };
        let file = dir.path().join("data.bin");
        std::fs::write(&file, pattern(2 * 1024 * 1024, 1)).unwrap();
        let remote = format!("{}/copy.bin", dir.path().display());

        let t = Transfer::default();
        t.cancel();
        let err = sftp.upload(&file, &remote, &t).await.unwrap_err();
        assert!(matches!(err, SftpFailure::Cancelled));
        assert!(!Path::new(&remote).exists());

        let local = dir.path().join("down.bin");
        let err = sftp
            .download(file.to_str().unwrap(), &local, &t)
            .await
            .unwrap_err();
        assert!(matches!(err, SftpFailure::Cancelled));
        assert!(!local.exists());
        assert!(!dir.path().join("down.bin.part").exists());

        sftp.close();
        client.session.backend.write(b"exit\r".to_vec()).unwrap();
        client.exit().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_while_running() {
        let Some((client, sftp, dir)) = open().await else {
            return;
        };
        let sftp = Arc::new(sftp);
        let file = dir.path().join("big.bin");
        std::fs::write(&file, pattern(100 * 1024 * 1024, 3)).unwrap();
        let remote = format!("{}/up.bin", dir.path().display());

        for upload in [true, false] {
            let t = Arc::new(Transfer::default());
            let local = dir.path().join("down.bin");
            let job = {
                let (sftp, t, file, remote, local) = (
                    sftp.clone(),
                    t.clone(),
                    file.clone(),
                    remote.clone(),
                    local.clone(),
                );
                tokio::spawn(async move {
                    if upload {
                        sftp.upload(&file, &remote, &t).await
                    } else {
                        std::fs::write(&remote, pattern(100 * 1024 * 1024, 3)).unwrap();
                        sftp.download(&remote, &local, &t).await
                    }
                })
            };
            // Wait until it's under way, then cancel.
            while t.done.load(Ordering::Relaxed) < 1024 * 1024 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let asked = std::time::Instant::now();
            t.cancel();
            let result = tokio::time::timeout(Duration::from_secs(5), job)
                .await
                .expect("cancel took too long")
                .unwrap();
            assert!(
                matches!(result, Err(SftpFailure::Cancelled)),
                "{upload}: {result:?}"
            );
            assert!(
                asked.elapsed() < Duration::from_secs(2),
                "{:?}",
                asked.elapsed()
            );
            if upload {
                assert!(!Path::new(&remote).exists(), "partial upload left behind");
            } else {
                assert!(!local.exists() && !dir.path().join("down.bin.part").exists());
            }
        }
        client.session.backend.write(b"exit\r".to_vec()).unwrap();
        client.exit().await;
    }
}
