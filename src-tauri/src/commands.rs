//! IPC surface for terminal sessions. Commands are `async` so they run on the Tokio runtime
//! rather than the main (UI) thread.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Serialize, Serializer};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, State};
use termex_pty::{PtyOptions, spawn_local};
use termex_session::{SessionError, SessionId, SessionManager};

use crate::config::AppConfig;

type Sessions<'a> = State<'a, Arc<SessionManager>>;

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("{0}")]
    Other(String),
}

impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type CmdResult<T = ()> = Result<T, CommandError>;

/// Non-output events for a session (JSON). Output bytes use a separate raw channel.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SessionEvent {
    /// `message` explains an abnormal end (e.g. connection lost, authentication failed).
    Exited {
        code: Option<u32>,
        message: Option<String>,
    },
    /// The connection needs an answer; reply with `ssh_prompt_reply(id, …)`.
    Prompt {
        id: u64,
        request: termex_ssh::PromptRequest,
    },
}

#[tauri::command]
pub async fn session_open_local(
    sessions: Sessions<'_>,
    config: State<'_, AppConfig>,
    cols: u16,
    rows: u16,
    cwd: Option<String>,
    output: Channel<InvokeResponseBody>,
    events: Channel<SessionEvent>,
) -> CmdResult<SessionId> {
    let shell = config.settings().shell;
    // A saved directory may have been deleted since; fall back to the default (home).
    let cwd = cwd.map(PathBuf::from).filter(|p| p.is_dir());
    let spawned = spawn_local(PtyOptions {
        program: shell.program,
        args: shell.args,
        cwd,
        env: shell.env.into_iter().collect(),
        cols,
        rows,
    })?;
    let id = sessions.insert(
        spawned,
        move |data: Vec<u8>| output.send(InvokeResponseBody::Raw(data)).is_ok(),
        move |exit| {
            let _ = events.send(SessionEvent::Exited {
                code: exit.code,
                message: exit.message,
            });
        },
    );
    tracing::info!(%id, cols, rows, "local session opened");
    Ok(id)
}

#[derive(Debug, Serialize)]
pub struct PaneInfo {
    cwd: Option<String>,
    /// `cwd` with the home directory shown as `~`.
    cwd_display: Option<String>,
    shell: Option<String>,
    foreground: Option<String>,
    /// Fixed title for remote sessions (`user@host`).
    title: Option<String>,
}

fn tilde(path: &str) -> String {
    let Some(home) = std::env::home_dir().and_then(|h| h.to_str().map(str::to_owned)) else {
        return path.to_owned();
    };
    if home.is_empty() {
        return path.to_owned();
    }
    match path.strip_prefix(&home) {
        Some("") => "~".into(),
        Some(rest) if rest.starts_with(std::path::MAIN_SEPARATOR) => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

/// Live directory and running program, for tab titles and close confirmations.
#[tauri::command]
pub async fn session_info(sessions: Sessions<'_>, id: SessionId) -> CmdResult<PaneInfo> {
    let info = sessions.info(&id)?;
    Ok(PaneInfo {
        cwd_display: info.cwd.as_deref().map(tilde),
        cwd: info.cwd,
        shell: info.shell,
        foreground: info.foreground,
        title: info.title,
    })
}

/// Quit after the UI has confirmed. The exit handler saves the workspace layout.
#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}

/// `binary` marks xterm `onBinary` data: each char is one byte (latin-1), not UTF-8 text.
#[tauri::command]
pub async fn session_write(
    sessions: Sessions<'_>,
    id: SessionId,
    data: String,
    binary: bool,
) -> CmdResult {
    let bytes = if binary {
        data.chars().map(|c| c as u32 as u8).collect()
    } else {
        data.into_bytes()
    };
    Ok(sessions.write(&id, bytes)?)
}

#[tauri::command]
pub async fn session_resize(
    sessions: Sessions<'_>,
    id: SessionId,
    cols: u16,
    rows: u16,
) -> CmdResult {
    Ok(sessions.resize(&id, cols, rows)?)
}

/// The UI reports bytes it has finished rendering; this drives backpressure.
#[tauri::command]
pub async fn session_ack(sessions: Sessions<'_>, id: SessionId, bytes: usize) -> CmdResult {
    match sessions.ack(&id, bytes) {
        // Late acks for a session that just ended are expected; ignore them.
        Err(SessionError::NotFound) => Ok(()),
        r => Ok(r?),
    }
}

#[tauri::command]
pub async fn session_close(sessions: Sessions<'_>, id: SessionId) -> CmdResult {
    match sessions.close(&id) {
        Err(SessionError::NotFound) => Ok(()),
        r => Ok(r?),
    }
}

/// Open a web page in the default browser.
pub fn open_in_browser(url: &str) -> CmdResult {
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("/usr/bin/open");
    // Not `cmd /c start`: it would treat the `&` in the URL as a command separator.
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(url)
        .spawn()
        .map(drop)
        .map_err(|e| CommandError::Other(e.to_string()))
}

/// Whether a link clicked in the terminal may be opened: only web pages. The text comes from
/// the terminal, which any server can write to, so no files, apps or other URL schemes.
fn is_web_link(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && url.len() <= 4096
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Open a link clicked in the terminal in the default browser.
#[tauri::command]
pub fn open_link(url: String) -> CmdResult {
    if !is_web_link(&url) {
        return Err(CommandError::Other("Only web links can be opened.".into()));
    }
    open_in_browser(&url)
}

/// Called when the UI (re)loads, so sessions orphaned by a reload don't linger.
#[tauri::command]
pub async fn session_close_all(sessions: Sessions<'_>) -> CmdResult<usize> {
    let n = sessions.close_all();
    if n > 0 {
        tracing::info!(count = n, "closed orphaned sessions");
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::{is_web_link, tilde};

    #[test]
    fn only_web_links_open() {
        assert!(is_web_link("https://sso.example.com/device?code=AB&x=1"));
        assert!(is_web_link("HTTP://example.com"));
        assert!(!is_web_link("file:///etc/passwd"));
        assert!(!is_web_link("javascript:alert(1)"));
        assert!(!is_web_link("ssh://host"));
        assert!(!is_web_link("-a Calculator"));
        assert!(!is_web_link("https://example.com/a b"));
        assert!(!is_web_link("https://example.com/\n"));
        assert!(!is_web_link("https"));
        assert!(!is_web_link(&format!("https://{}", "a".repeat(5000))));
    }

    #[test]
    fn tilde_abbreviates_home_only_on_component_boundary() {
        let home = std::env::home_dir().unwrap().to_str().unwrap().to_owned();
        assert_eq!(tilde(&home), "~");
        assert_eq!(tilde(&format!("{home}/code")), "~/code");
        assert_eq!(tilde(&format!("{home}x/code")), format!("{home}x/code"));
        assert_eq!(tilde("/tmp"), "/tmp");
    }
}
