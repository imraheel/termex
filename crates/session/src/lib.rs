//! Terminal session plumbing shared by every session kind (local PTY now, SSH later).
//!
//! Data path: backend output -> [`run_output_pump`] (batching + backpressure) -> [`OutputSink`]
//! (the UI transport). The UI acknowledges rendered bytes via [`SessionManager::ack`], which
//! releases [`FlowControl`] so a fast producer can never outrun the renderer.

mod flow;
mod manager;
mod pump;

pub use flow::FlowControl;
pub use manager::SessionManager;
pub use pump::{OutputConfig, OutputSink, run_output_pump};

use bytes::Bytes;
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};

pub type SessionId = uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("session not found")]
    NotFound,
    #[error("session is closed")]
    Closed,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

/// Control side of a running session. Output flows separately through [`SpawnedSession::output`].
pub trait SessionBackend: Send + Sync + 'static {
    /// Queue bytes for the remote/child process. Must not block.
    fn write(&self, data: Vec<u8>) -> Result<(), SessionError>;
    fn resize(&self, cols: u16, rows: u16) -> Result<(), SessionError>;
    /// Terminate the session. Output ends once the backend has shut down.
    fn close(&self);
    /// Best-effort live details (directory, running program). Cheap enough to poll.
    fn info(&self) -> SessionInfo {
        SessionInfo::default()
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SessionInfo {
    /// Current working directory of the shell.
    pub cwd: Option<String>,
    /// Name of the shell process, e.g. `zsh`.
    pub shell: Option<String>,
    /// Name of the program in the foreground, if it isn't the shell itself (e.g. `vim`).
    pub foreground: Option<String>,
    /// Fixed label for sessions without a local process, e.g. `deploy@web-01` for SSH.
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExitInfo {
    pub code: Option<u32>,
    /// Why the session ended, when it wasn't a normal exit (e.g. "Connection lost").
    pub message: Option<String>,
}

/// A freshly started session, ready to be registered with a [`SessionManager`].
pub struct SpawnedSession {
    pub backend: Box<dyn SessionBackend>,
    /// Raw output chunks; closes when the backend reaches EOF.
    pub output: mpsc::Receiver<Bytes>,
    /// Resolves when the process/connection has exited.
    pub exit: oneshot::Receiver<ExitInfo>,
}
