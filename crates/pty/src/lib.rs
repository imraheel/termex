//! Local shell sessions. PTY reads/writes are blocking, so each session uses three small
//! OS threads (reader, writer, exit waiter) and talks to async code through channels.

mod procinfo;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;
use std::thread;

use bytes::Bytes;
use parking_lot::Mutex;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use termex_session::{ExitInfo, SessionBackend, SessionError, SessionInfo, SpawnedSession};
use tokio::sync::{mpsc, oneshot};

const READ_CHUNK: usize = 64 * 1024;
/// Output chunks buffered between the reader thread and the pump. When full, the reader
/// blocks, the kernel PTY buffer fills, and the child process is paused by the OS.
const OUTPUT_QUEUE: usize = 16;

#[derive(Debug, Clone)]
pub struct PtyOptions {
    /// Program to run. Defaults to the user's shell (see `default_shell`).
    pub program: Option<String>,
    /// Arguments. Defaults to `["-l"]` (login shell) when `program` is the default shell.
    pub args: Option<Vec<String>>,
    /// Working directory. Defaults to the user's home directory.
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
}

impl Default for PtyOptions {
    fn default() -> Self {
        Self {
            program: None,
            args: None,
            cwd: None,
            env: Vec::new(),
            cols: 80,
            rows: 24,
        }
    }
}

fn other(e: impl std::fmt::Display) -> SessionError {
    SessionError::Other(e.to_string())
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// The user's shell and its arguments, when the settings name none: their login shell on
/// macOS/Linux; PowerShell on Windows (PowerShell 7 if installed, else Windows PowerShell).
#[cfg(unix)]
fn default_shell() -> (String, Vec<String>) {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/zsh".into());
    (shell, vec!["-l".into()])
}

#[cfg(windows)]
fn default_shell() -> (String, Vec<String>) {
    let shell = ["pwsh.exe", "powershell.exe"]
        .into_iter()
        .find(|exe| on_path(exe))
        .map(str::to_owned)
        .or_else(|| std::env::var("COMSPEC").ok())
        .unwrap_or_else(|| "cmd.exe".into());
    let args = if shell.ends_with("cmd.exe") {
        Vec::new()
    } else {
        vec!["-NoLogo".into()]
    };
    (shell, args)
}

#[cfg(windows)]
fn on_path(exe: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(exe).is_file()))
}

pub fn spawn_local(opts: PtyOptions) -> Result<SpawnedSession, SessionError> {
    let pair = native_pty_system()
        .openpty(size(opts.cols, opts.rows))
        .map_err(other)?;

    let (program, default_args) = match opts.program {
        Some(p) => (p, Vec::new()),
        None => default_shell(),
    };
    let mut cmd = CommandBuilder::new(&program);
    cmd.args(opts.args.unwrap_or(default_args));
    if let Some(cwd) = opts.cwd.or_else(home_dir) {
        cmd.cwd(cwd);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Termex");
    cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    // Apps launched from Finder get no locale; without one, shells mangle UTF-8 input.
    if cfg!(unix) && std::env::var_os("LANG").is_none() {
        cmd.env("LANG", "en_US.UTF-8");
    }
    for (k, v) in opts.env {
        cmd.env(k, v);
    }

    let mut child = pair.slave.spawn_command(cmd).map_err(other)?;
    // Our copy of the slave must be closed, or the reader never sees EOF when the child exits.
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().map_err(other)?;
    let mut writer = pair.master.take_writer().map_err(other)?;
    let killer = child.clone_killer();
    let shell_pid = child.process_id();

    let (out_tx, out_rx) = mpsc::channel::<Bytes>(OUTPUT_QUEUE);
    thread::Builder::new()
        .name("pty-reader".into())
        .spawn(move || {
            let mut buf = vec![0u8; READ_CHUNK];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if out_tx
                            .blocking_send(Bytes::copy_from_slice(&buf[..n]))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    // macOS reports EIO on the master once the child side is gone.
                    Err(_) => break,
                }
            }
        })?;

    let (in_tx, in_rx) = std_mpsc::channel::<Vec<u8>>();
    thread::Builder::new()
        .name("pty-writer".into())
        .spawn(move || {
            for data in in_rx {
                if writer
                    .write_all(&data)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        })?;

    let (exit_tx, exit_rx) = oneshot::channel();
    thread::Builder::new()
        .name("pty-wait".into())
        .spawn(move || {
            let code = child.wait().ok().map(|s| s.exit_code());
            let _ = exit_tx.send(ExitInfo {
                code,
                message: None,
            });
        })?;

    Ok(SpawnedSession {
        backend: Box::new(LocalPty {
            master: Mutex::new(pair.master),
            input: in_tx,
            killer: Mutex::new(killer),
            shell_pid,
        }),
        output: out_rx,
        exit: exit_rx,
    })
}

struct LocalPty {
    master: Mutex<Box<dyn MasterPty + Send>>,
    input: std_mpsc::Sender<Vec<u8>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    shell_pid: Option<u32>,
}

impl SessionBackend for LocalPty {
    fn write(&self, data: Vec<u8>) -> Result<(), SessionError> {
        self.input.send(data).map_err(|_| SessionError::Closed)
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<(), SessionError> {
        self.master.lock().resize(size(cols, rows)).map_err(other)
    }

    fn close(&self) {
        // Already-exited children return an error here; nothing to do in that case.
        let _ = self.killer.lock().kill();
    }

    fn info(&self) -> SessionInfo {
        let Some(pid) = self.shell_pid else {
            return SessionInfo::default();
        };
        SessionInfo {
            cwd: procinfo::cwd(pid),
            shell: procinfo::name(pid),
            foreground: self.foreground_leader().and_then(procinfo::name),
            title: None,
        }
    }
}

impl LocalPty {
    /// The terminal's foreground process group leader, if it isn't the shell itself.
    #[cfg(unix)]
    fn foreground_leader(&self) -> Option<u32> {
        let leader = self.master.lock().process_group_leader()?;
        let leader = u32::try_from(leader).ok()?;
        (Some(leader) != self.shell_pid).then_some(leader)
    }

    #[cfg(not(unix))]
    fn foreground_leader(&self) -> Option<u32> {
        None
    }
}

impl Drop for LocalPty {
    fn drop(&mut self) {
        self.close();
    }
}

fn home_dir() -> Option<PathBuf> {
    // `HOME` on macOS/Linux, the user profile folder on Windows.
    std::env::home_dir()
}
