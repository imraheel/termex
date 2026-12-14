//! SFTP commands: one SFTP session per terminal session, opened on its SSH connection,
//! plus background transfers that report progress as `sftp-transfer` events.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use termex_session::SessionId;
use termex_ssh::sftp::{RemoteEntry, Sftp, SftpFailure, Transfer, join_remote};

use crate::commands::{CmdResult, CommandError};
use crate::ssh::Connections;

/// Open SFTP sessions, by the terminal session whose connection they use.
#[derive(Default)]
pub struct SftpSessions(tokio::sync::Mutex<HashMap<SessionId, Arc<Sftp>>>);

#[derive(Default)]
pub struct Transfers {
    next: AtomicU64,
    running: Mutex<HashMap<u64, Arc<Transfer>>>,
}

fn failed(e: SftpFailure) -> CommandError {
    CommandError::Other(e.to_string())
}

impl SftpSessions {
    async fn get(&self, connections: &Connections, session: SessionId) -> CmdResult<Arc<Sftp>> {
        let mut map = self.0.lock().await;
        if let Some(s) = map.get(&session) {
            return Ok(s.clone());
        }
        let conn = connections
            .get(session)
            .ok_or_else(|| CommandError::Other("This session isn't connected.".into()))?;
        let sftp = Arc::new(Sftp::open(conn).await.map_err(failed)?);
        map.insert(session, sftp.clone());
        Ok(sftp)
    }
}

#[derive(Serialize)]
pub struct SftpOpened {
    /// The login directory.
    home: String,
}

/// Start SFTP on the session's connection (again, with `fresh`, e.g. after it broke).
#[tauri::command]
pub async fn sftp_open(
    sftps: State<'_, SftpSessions>,
    connections: State<'_, Connections>,
    session: SessionId,
    fresh: bool,
) -> CmdResult<SftpOpened> {
    if fresh {
        if let Some(old) = sftps.0.lock().await.remove(&session) {
            old.close();
        }
    }
    let sftp = sftps.get(&connections, session).await?;
    let home = sftp.realpath(".").await.map_err(failed)?;
    Ok(SftpOpened { home })
}

/// The panel closed: end the SFTP session (transfers still running keep it until done).
#[tauri::command]
pub async fn sftp_close(sftps: State<'_, SftpSessions>, session: SessionId) -> CmdResult {
    if let Some(s) = sftps.0.lock().await.remove(&session) {
        // Transfers hold their own reference and finish first.
        if Arc::strong_count(&s) == 1 {
            s.close();
        }
    }
    Ok(())
}

macro_rules! sftp_command {
    ($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty, |$s:ident| $body:expr) => {
        $(#[$doc])*
        #[tauri::command]
        pub async fn $name(
            sftps: State<'_, SftpSessions>,
            connections: State<'_, Connections>,
            session: SessionId,
            $($arg: $ty),*
        ) -> CmdResult<$ret> {
            let $s = sftps.get(&connections, session).await?;
            $body.await.map_err(failed)
        }
    };
}

sftp_command!(sftp_list(path: String) -> Vec<RemoteEntry>, |s| s
    .list(&path));
sftp_command!(sftp_mkdir(path: String) -> (), |s| s.mkdir(&path));
sftp_command!(sftp_rename(from: String, to: String) -> (), |s| s
    .rename(&from, &to));
sftp_command!(sftp_chmod(path: String, mode: u32) -> (), |s| s
    .chmod(&path, mode));
sftp_command!(
    /// Delete files and folders (with their contents).
    sftp_delete(paths: Vec<String>) -> (),
    |s| async move {
        for p in &paths {
            s.remove(p).await?;
        }
        Ok(())
    }
);
sftp_command!(
    /// Absolute form of a path the user typed (`~` and relative paths are from home).
    sftp_resolve(path: String) -> Option<String>,
    |s| async move {
        let p = path.trim();
        let p = match p.strip_prefix('~') {
            Some(rest) => format!(".{rest}"),
            None => p.to_owned(),
        };
        match s.realpath(&p).await {
            Ok(abs) => Ok(s.stat(&abs).await?.map(|_| abs)),
            Err(_) => Ok(None),
        }
    }
);

// ---- transfers

#[derive(Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Direction {
    Upload,
    Download,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum TransferState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Serialize)]
struct TransferUpdate {
    id: u64,
    session: SessionId,
    direction: Direction,
    /// File or folder name being transferred.
    name: String,
    /// Where it goes: a local path, or a remote path.
    dest: String,
    /// The remote folder it's uploaded into, so the panel can refresh.
    remote_dir: Option<String>,
    state: TransferState,
    done: u64,
    total: u64,
    /// File being transferred now, within a folder.
    current: String,
    error: Option<String>,
}

const EVENT: &str = "sftp-transfer";

/// A path in `dir` named `name`, or `name (1)`, `name (2)`… if it exists.
fn unique_local(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("some name is free")
}

fn file_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_owned()
}

#[allow(clippy::too_many_arguments)]
fn run_transfer(
    app: AppHandle,
    transfers: &Transfers,
    sftp: Arc<Sftp>,
    session: SessionId,
    direction: Direction,
    name: String,
    dest: String,
    remote_dir: Option<String>,
    work: impl FnOnce(
        Arc<Sftp>,
        Arc<Transfer>,
    ) -> futures::future::BoxFuture<'static, Result<(), SftpFailure>>
    + Send
    + 'static,
) -> u64 {
    let id = transfers.next.fetch_add(1, Ordering::Relaxed) + 1;
    let t = Arc::new(Transfer::default());
    transfers.running.lock().insert(id, t.clone());
    let mut update = TransferUpdate {
        id,
        session,
        direction,
        name,
        dest,
        remote_dir,
        state: TransferState::Running,
        done: 0,
        total: 0,
        current: String::new(),
        error: None,
    };
    let _ = app.emit(EVENT, &update);
    tauri::async_runtime::spawn(async move {
        let mut job = work(sftp, t.clone());
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        let result = loop {
            tokio::select! {
                r = &mut job => break r,
                _ = tick.tick() => {
                    update.done = t.done.load(Ordering::Relaxed);
                    update.total = t.total.load(Ordering::Relaxed);
                    update.current = t.current();
                    let _ = app.emit(EVENT, &update);
                }
            }
        };
        update.done = t.done.load(Ordering::Relaxed);
        update.total = t.total.load(Ordering::Relaxed);
        update.current.clear();
        update.state = match &result {
            Ok(()) => TransferState::Done,
            Err(SftpFailure::Cancelled) => TransferState::Cancelled,
            Err(e) => {
                update.error = Some(e.to_string());
                TransferState::Failed
            }
        };
        match &result {
            Ok(()) => tracing::info!(id, bytes = update.done, "transfer finished"),
            Err(e) => tracing::warn!(id, error = %e, "transfer ended"),
        }
        if let Some(transfers) = app.try_state::<Transfers>() {
            transfers.running.lock().remove(&id);
        }
        let _ = app.emit(EVENT, &update);
    });
    id
}

/// Download a remote file or folder. Into `local_dir` (under a free name), or to exactly
/// `local_path` (a save dialog's answer, already confirmed if it replaces a file).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn sftp_download(
    app: AppHandle,
    sftps: State<'_, SftpSessions>,
    connections: State<'_, Connections>,
    transfers: State<'_, Transfers>,
    session: SessionId,
    remote: String,
    local_dir: Option<PathBuf>,
    local_path: Option<PathBuf>,
) -> CmdResult<u64> {
    let sftp = sftps.get(&connections, session).await?;
    let name = file_name(&remote);
    let local = match (local_path, local_dir) {
        (Some(p), _) => p,
        (None, Some(dir)) => unique_local(&dir, &name),
        (None, None) => return Err(CommandError::Other("No destination given.".into())),
    };
    let dest = local.display().to_string();
    Ok(run_transfer(
        app.clone(),
        &transfers,
        sftp,
        session,
        Direction::Download,
        name,
        dest,
        None,
        move |sftp, t| Box::pin(async move { sftp.download(&remote, &local, &t).await }),
    ))
}

/// Upload a local file or folder into `remote_dir` (replacing what has the same name).
#[tauri::command]
pub async fn sftp_upload(
    app: AppHandle,
    sftps: State<'_, SftpSessions>,
    connections: State<'_, Connections>,
    transfers: State<'_, Transfers>,
    session: SessionId,
    local: PathBuf,
    remote_dir: String,
) -> CmdResult<u64> {
    let sftp = sftps.get(&connections, session).await?;
    let name = local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| CommandError::Other(format!("Can't upload {}", local.display())))?;
    let remote = join_remote(&remote_dir, &name);
    Ok(run_transfer(
        app.clone(),
        &transfers,
        sftp,
        session,
        Direction::Upload,
        name,
        remote.clone(),
        Some(remote_dir),
        move |sftp, t| Box::pin(async move { sftp.upload(&local, &remote, &t).await }),
    ))
}

#[tauri::command]
pub fn sftp_cancel(transfers: State<'_, Transfers>, id: u64) {
    if let Some(t) = transfers.running.lock().get(&id) {
        t.cancel();
    }
}

/// The user's Downloads folder (default destination).
#[tauri::command]
pub fn sftp_downloads_dir() -> Option<PathBuf> {
    let dir = crate::ssh::home().join("Downloads");
    dir.is_dir().then_some(dir)
}

/// Show a downloaded file in Finder.
#[tauri::command]
pub fn reveal_path(path: PathBuf) -> CmdResult {
    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open")
        .arg("-R")
        .arg(&path)
        .status();
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .status();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let status = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(&path))
        .status();
    status
        .map(|_| ())
        .map_err(|e| CommandError::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_local_names() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unique_local(dir.path(), "a.txt"), dir.path().join("a.txt"));
        std::fs::write(dir.path().join("a.txt"), "").unwrap();
        std::fs::write(dir.path().join("a (1).txt"), "").unwrap();
        assert_eq!(
            unique_local(dir.path(), "a.txt"),
            dir.path().join("a (2).txt")
        );
        std::fs::create_dir(dir.path().join("logs")).unwrap();
        assert_eq!(
            unique_local(dir.path(), "logs"),
            dir.path().join("logs (1)")
        );
        std::fs::write(dir.path().join(".env"), "").unwrap();
        assert_eq!(
            unique_local(dir.path(), ".env"),
            dir.path().join(".env (1)")
        );
    }

    #[test]
    fn names_from_paths() {
        assert_eq!(file_name("/var/log/syslog"), "syslog");
        assert_eq!(file_name("/var/log/"), "log");
    }
}
