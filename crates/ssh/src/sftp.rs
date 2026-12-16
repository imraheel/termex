//! SFTP on an existing SSH connection: browse, change files, and transfer them.
//!
//! Transfers are pipelined like OpenSSH's `sftp`: many read/write requests are in flight at
//! once, so throughput isn't limited by round trips. Downloads go to a `.part` file that's
//! renamed when complete; cancelling removes the partial file on either side.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use futures::StreamExt;
use futures::stream::{FuturesOrdered, FuturesUnordered};
use russh_sftp::client::RawSftpSession;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::{FileAttributes, FileType, OpenFlags, SftpHandle, StatusCode};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::ConnectionRef;
use crate::connection::Connection;

/// Bytes per read/write request (what OpenSSH uses; every server accepts it).
const CHUNK: u32 = 32 * 1024;
/// Requests in flight per file (64 × 32 KiB = 2 MiB window).
const IN_FLIGHT: usize = 64;
const TIMEOUT_SECS: u64 = 30;
/// How deep folder transfers and deletes go (guards against symlink loops).
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Dir,
    File,
    Link,
    Other,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemoteEntry {
    pub name: String,
    pub kind: EntryKind,
    pub size: u64,
    /// Seconds since the epoch.
    pub modified: Option<u32>,
    /// Permission bits (`0o755`), without the file type.
    pub mode: Option<u32>,
    /// For links: whether they point to a directory (they can be opened like one).
    pub link_to_dir: bool,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum SftpFailure {
    #[error("{0}")]
    Failed(String),
    #[error("Cancelled")]
    Cancelled,
}

type Result<T> = std::result::Result<T, SftpFailure>;

fn describe(e: SftpError) -> SftpFailure {
    SftpFailure::Failed(match e {
        SftpError::Status(s) => {
            let code = match s.status_code {
                StatusCode::NoSuchFile => "No such file or folder".to_owned(),
                StatusCode::PermissionDenied => "Permission denied".to_owned(),
                StatusCode::NoConnection | StatusCode::ConnectionLost => {
                    "The connection was lost".to_owned()
                }
                StatusCode::OpUnsupported => "Not supported by the server".to_owned(),
                other => other.to_string(),
            };
            // The server's message often just repeats the code.
            if s.error_message.is_empty() || s.error_message.eq_ignore_ascii_case(&code) {
                code
            } else {
                format!("{code} ({})", s.error_message)
            }
        }
        SftpError::Timeout => "The server didn't answer in time".to_owned(),
        other => other.to_string(),
    })
}

fn is_eof(e: &SftpError) -> bool {
    matches!(e, SftpError::Status(s) if s.status_code == StatusCode::Eof)
}

fn io_failure(what: &str, path: &Path, e: std::io::Error) -> SftpFailure {
    SftpFailure::Failed(format!("{what} {}: {e}", path.display()))
}

/// `dir` + `/` + `name`, for remote (POSIX) paths.
pub fn join_remote(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

fn remote_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

fn entry(name: String, a: &FileAttributes) -> RemoteEntry {
    let kind = match a.file_type() {
        FileType::Dir => EntryKind::Dir,
        FileType::File => EntryKind::File,
        FileType::Symlink => EntryKind::Link,
        FileType::Other => EntryKind::Other,
    };
    RemoteEntry {
        name,
        kind,
        size: a.size.unwrap_or(0),
        modified: a.mtime,
        mode: a.permissions.map(|p| p & 0o7777),
        link_to_dir: false,
    }
}

/// Progress of one transfer (possibly many files), shared with whoever displays it.
#[derive(Default)]
pub struct Transfer {
    pub done: AtomicU64,
    pub total: AtomicU64,
    cancelled: AtomicBool,
    /// The file being transferred now (relative to what was asked for).
    current: Mutex<String>,
}

impl Transfer {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn current(&self) -> String {
        self.current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(SftpFailure::Cancelled)
        } else {
            Ok(())
        }
    }

    fn set_current(&self, name: String) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = name;
    }

    fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }
}

/// An SFTP session on an SSH connection (keeps the connection open while it exists).
pub struct Sftp {
    raw: Arc<RawSftpSession>,
    _conn: Arc<Connection>,
}

impl Sftp {
    /// Start the `sftp` subsystem on the connection a shell session uses.
    pub async fn open(mut conn: ConnectionRef) -> Result<Self> {
        let conn = conn
            .wait()
            .await
            .ok_or_else(|| SftpFailure::Failed("The SSH connection is closed.".into()))?;
        let channel = conn
            .handle()
            .channel_open_session()
            .await
            .map_err(|e| SftpFailure::Failed(format!("Could not open a channel: {e}")))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| SftpFailure::Failed(format!("The server refused SFTP: {e}")))?;
        let raw = RawSftpSession::new(channel.into_stream());
        raw.set_timeout(TIMEOUT_SECS);
        raw.init().await.map_err(|e| {
            SftpFailure::Failed(format!("SFTP isn't available on this server ({e})."))
        })?;
        Ok(Self {
            raw: Arc::new(raw),
            _conn: conn,
        })
    }

    pub fn close(&self) {
        let _ = self.raw.close_session();
    }

    /// Absolute form of `path` (`.` is the login directory).
    pub async fn realpath(&self, path: &str) -> Result<String> {
        let name = self.raw.realpath(path.to_owned()).await.map_err(describe)?;
        name.files
            .first()
            .map(|f| f.filename.to_string())
            .ok_or_else(|| SftpFailure::Failed("The server returned no path.".into()))
    }

    /// `None` if nothing exists at `path`. Follows links.
    pub async fn stat(&self, path: &str) -> Result<Option<RemoteEntry>> {
        match self.raw.stat(path.to_owned()).await {
            Ok(a) => Ok(Some(entry(remote_name(path).to_owned(), &a.attrs))),
            Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(None),
            Err(e) => Err(describe(e)),
        }
    }

    /// Directory contents (without `.` and `..`), folders first, then by name.
    pub async fn list(&self, path: &str) -> Result<Vec<RemoteEntry>> {
        let handle = self
            .raw
            .opendir(path.to_owned())
            .await
            .map_err(describe)?
            .handle;
        let mut entries = Vec::new();
        let result = loop {
            match self.raw.readdir(handle.clone()).await {
                Ok(name) => {
                    for f in name.files {
                        let n = f.filename.to_string();
                        if n != "." && n != ".." {
                            entries.push(entry(n, &f.attrs));
                        }
                    }
                }
                Err(e) if is_eof(&e) => break Ok(()),
                Err(e) => break Err(describe(e)),
            }
        };
        let _ = self.raw.close(handle).await;
        result?;
        // Links: find out which ones lead to folders (they open like one).
        let links: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind == EntryKind::Link)
            .map(|(i, _)| i)
            .collect();
        // Owned futures (no borrowed closures) so callers can box this future as Send.
        let mut checks = Vec::with_capacity(links.len());
        for &i in &links {
            let raw = self.raw.clone();
            let p = join_remote(path, &entries[i].name);
            checks.push(async move { matches!(raw.stat(p).await, Ok(a) if a.attrs.is_dir()) });
        }
        let targets = futures::future::join_all(checks).await;
        for (&i, is_dir) in links.iter().zip(targets) {
            entries[i].link_to_dir = is_dir;
        }
        entries.sort_by(|a, b| {
            let dir = |e: &RemoteEntry| !(e.kind == EntryKind::Dir || e.link_to_dir);
            dir(a)
                .cmp(&dir(b))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        self.raw
            .mkdir(path.to_owned(), FileAttributes::empty())
            .await
            .map(|_| ())
            .map_err(describe)
    }

    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        if self.stat(to).await?.is_some() {
            return Err(SftpFailure::Failed(format!(
                "{} already exists.",
                remote_name(to)
            )));
        }
        self.raw
            .rename(from.to_owned(), to.to_owned())
            .await
            .map(|_| ())
            .map_err(describe)
    }

    pub async fn chmod(&self, path: &str, mode: u32) -> Result<()> {
        let attrs = FileAttributes {
            permissions: Some(mode & 0o7777),
            ..FileAttributes::empty()
        };
        self.raw
            .setstat(path.to_owned(), attrs)
            .await
            .map(|_| ())
            .map_err(describe)
    }

    /// Delete a file, link, or folder with everything in it.
    pub async fn remove(&self, path: &str) -> Result<()> {
        let attrs = self
            .raw
            .lstat(path.to_owned())
            .await
            .map_err(describe)?
            .attrs;
        if attrs.is_dir() {
            self.remove_dir(path.to_owned(), 0).await
        } else {
            self.raw
                .remove(path.to_owned())
                .await
                .map(|_| ())
                .map_err(describe)
        }
    }

    fn remove_dir(&self, path: String, depth: usize) -> futures::future::BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if depth > MAX_DEPTH {
                return Err(SftpFailure::Failed("Folders are nested too deeply.".into()));
            }
            for e in self.list(&path).await? {
                let child = join_remote(&path, &e.name);
                if e.kind == EntryKind::Dir {
                    self.remove_dir(child, depth + 1).await?;
                } else {
                    self.raw.remove(child).await.map_err(describe)?;
                }
            }
            self.raw.rmdir(path).await.map(|_| ()).map_err(describe)
        })
    }

    // ---- transfers

    /// Download a file or folder to exactly `local` (which must not exist).
    pub async fn download(&self, remote: &str, local: &Path, t: &Transfer) -> Result<()> {
        let top = self
            .stat(remote)
            .await?
            .ok_or_else(|| SftpFailure::Failed(format!("{remote} no longer exists.")))?;
        if top.kind != EntryKind::Dir {
            t.total.store(top.size, Ordering::Relaxed);
            t.set_current(remote_name(remote).to_owned());
            return self.download_file(remote, local, top.size, t).await;
        }
        // A folder: list everything first so the total is known.
        let mut files = Vec::new();
        let mut dirs = vec![PathBuf::new()];
        self.walk_remote(remote, PathBuf::new(), &mut files, &mut dirs, 0, t)
            .await?;
        t.total
            .store(files.iter().map(|(_, _, s)| s).sum(), Ordering::Relaxed);
        for d in &dirs {
            let p = local.join(d);
            tokio::fs::create_dir_all(&p)
                .await
                .map_err(|e| io_failure("Could not create", &p, e))?;
        }
        for (remote_path, rel, size) in files {
            t.check()?;
            t.set_current(rel.display().to_string());
            self.download_file(&remote_path, &local.join(&rel), size, t)
                .await?;
        }
        Ok(())
    }

    fn walk_remote<'a>(
        &'a self,
        dir: &'a str,
        rel: PathBuf,
        files: &'a mut Vec<(String, PathBuf, u64)>,
        dirs: &'a mut Vec<PathBuf>,
        depth: usize,
        t: &'a Transfer,
    ) -> futures::future::BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            t.check()?;
            if depth > MAX_DEPTH {
                return Err(SftpFailure::Failed("Folders are nested too deeply.".into()));
            }
            for e in self.list(dir).await? {
                let remote = join_remote(dir, &e.name);
                let child = rel.join(&e.name);
                match e.kind {
                    EntryKind::Dir => {
                        dirs.push(child.clone());
                        self.walk_remote(&remote, child, files, dirs, depth + 1, t)
                            .await?;
                    }
                    // Links to files are copied as files; links to folders are skipped
                    // (they can loop).
                    EntryKind::File => files.push((remote, child, e.size)),
                    EntryKind::Link if !e.link_to_dir => {
                        if let Some(target) = self.stat(&remote).await? {
                            files.push((remote, child, target.size));
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        })
    }

    async fn download_file(
        &self,
        remote: &str,
        local: &Path,
        size: u64,
        t: &Transfer,
    ) -> Result<()> {
        let mut part = local.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        let result = self.download_to(remote, &part, size, t).await;
        match result {
            Ok(()) => tokio::fs::rename(&part, local)
                .await
                .map_err(|e| io_failure("Could not save", local, e)),
            Err(e) => {
                let _ = tokio::fs::remove_file(&part).await;
                Err(e)
            }
        }
    }

    async fn download_to(&self, remote: &str, part: &Path, size: u64, t: &Transfer) -> Result<()> {
        let mut file = tokio::fs::File::create(part)
            .await
            .map_err(|e| io_failure("Could not create", part, e))?;
        let handle = self
            .raw
            .open(remote.to_owned(), OpenFlags::READ, FileAttributes::empty())
            .await
            .map_err(describe)?
            .handle;
        let result = self.read_into(&handle, &mut file, part, size, t).await;
        let _ = self.raw.close(handle).await;
        result?;
        file.flush()
            .await
            .map_err(|e| io_failure("Could not write", part, e))?;
        Ok(())
    }

    async fn read_into(
        &self,
        handle: &SftpHandle,
        file: &mut tokio::fs::File,
        path: &Path,
        size: u64,
        t: &Transfer,
    ) -> Result<()> {
        let raw = &self.raw;
        // Reads in flight, answered in order; owned futures (see write_from).
        let mut offsets = (0..size).step_by(CHUNK as usize);
        let mut replies = FuturesOrdered::new();
        let mut request = |replies: &mut FuturesOrdered<_>| {
            if let Some(off) = offsets.next() {
                let (raw, handle) = (raw.clone(), handle.clone());
                replies.push_back(async move { (off, raw.read(handle, off, CHUNK).await) });
            }
        };
        for _ in 0..IN_FLIGHT {
            request(&mut replies);
        }
        let mut pos = 0u64;
        // Parts the server answered only partly (allowed by the protocol): fetched afterwards.
        let mut gaps: Vec<(u64, u64)> = Vec::new();
        let mut end = size;
        while let Some((off, reply)) = replies.next().await {
            t.check()?;
            request(&mut replies);
            let data = match reply {
                Ok(d) => d.data,
                // The file got shorter while we read it.
                Err(e) if is_eof(&e) => {
                    end = end.min(off);
                    continue;
                }
                Err(e) => return Err(describe(e)),
            };
            if off >= end {
                continue;
            }
            if off != pos {
                file.seek(std::io::SeekFrom::Start(off))
                    .await
                    .map_err(|e| io_failure("Could not write", path, e))?;
            }
            file.write_all(&data)
                .await
                .map_err(|e| io_failure("Could not write", path, e))?;
            pos = off + data.len() as u64;
            t.add(data.len() as u64);
            let wanted = u64::from(CHUNK).min(size - off);
            if (data.len() as u64) < wanted {
                gaps.push((pos, wanted - data.len() as u64));
            }
        }
        drop(replies);
        for (mut off, mut len) in gaps {
            while len > 0 && off < end {
                t.check()?;
                let data = match raw
                    .read(handle.clone(), off, len.min(u64::from(CHUNK)) as u32)
                    .await
                {
                    Ok(d) if !d.data.is_empty() => d.data,
                    Ok(_) => break,
                    Err(e) if is_eof(&e) => break,
                    Err(e) => return Err(describe(e)),
                };
                file.seek(std::io::SeekFrom::Start(off))
                    .await
                    .map_err(|e| io_failure("Could not write", path, e))?;
                file.write_all(&data)
                    .await
                    .map_err(|e| io_failure("Could not write", path, e))?;
                off += data.len() as u64;
                len = len.saturating_sub(data.len() as u64);
                t.add(data.len() as u64);
            }
        }
        if end < size {
            file.set_len(end)
                .await
                .map_err(|e| io_failure("Could not write", path, e))?;
        }
        Ok(())
    }

    /// Upload a local file or folder to exactly `remote` (replacing a file there).
    pub async fn upload(&self, local: &Path, remote: &str, t: &Transfer) -> Result<()> {
        let meta = tokio::fs::metadata(local)
            .await
            .map_err(|e| io_failure("Could not read", local, e))?;
        if !meta.is_dir() {
            t.total.store(meta.len(), Ordering::Relaxed);
            t.set_current(
                local
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
            return self.upload_file(local, remote, t).await;
        }
        let mut files = Vec::new();
        let mut dirs = vec![PathBuf::new()];
        walk_local(local, PathBuf::new(), &mut files, &mut dirs, 0)?;
        t.total
            .store(files.iter().map(|(_, s)| s).sum(), Ordering::Relaxed);
        for d in &dirs {
            t.check()?;
            let path = remote_path(remote, d);
            if self.stat(&path).await?.is_none() {
                self.mkdir(&path).await?;
            }
        }
        for (rel, _) in files {
            t.check()?;
            t.set_current(rel.display().to_string());
            self.upload_file(&local.join(&rel), &remote_path(remote, &rel), t)
                .await?;
        }
        Ok(())
    }

    async fn upload_file(&self, local: &Path, remote: &str, t: &Transfer) -> Result<()> {
        let mut file = tokio::fs::File::open(local)
            .await
            .map_err(|e| io_failure("Could not read", local, e))?;
        let mode = local_mode(&file).await;
        let attrs = FileAttributes {
            permissions: mode,
            ..FileAttributes::empty()
        };
        let handle = self
            .raw
            .open(
                remote.to_owned(),
                OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE,
                attrs,
            )
            .await
            .map_err(describe)?
            .handle;
        let result = self.write_from(&handle, &mut file, local, t).await;
        let closed = self.raw.close(handle).await;
        match result {
            Ok(()) => closed.map(|_| ()).map_err(describe),
            Err(e) => {
                // Don't leave a partial file behind.
                let _ = self.raw.remove(remote.to_owned()).await;
                Err(e)
            }
        }
    }

    async fn write_from(
        &self,
        handle: &SftpHandle,
        file: &mut tokio::fs::File,
        path: &Path,
        t: &Transfer,
    ) -> Result<()> {
        // Read the local file chunk by chunk, keeping IN_FLIGHT writes going. The futures
        // own what they use, so the whole transfer can run as a Send task.
        let mut writes = FuturesUnordered::new();
        let mut off = 0u64;
        let mut eof = false;
        loop {
            t.check()?;
            while !eof && writes.len() < IN_FLIGHT {
                let mut buf = vec![0u8; CHUNK as usize];
                let mut n = 0;
                while n < buf.len() {
                    let m = file
                        .read(&mut buf[n..])
                        .await
                        .map_err(|e| io_failure("Could not read", path, e))?;
                    if m == 0 {
                        eof = true;
                        break;
                    }
                    n += m;
                }
                if n == 0 {
                    break;
                }
                buf.truncate(n);
                let (raw, handle) = (self.raw.clone(), handle.clone());
                writes.push(async move { raw.write(handle, off, buf).await.map(|_| n as u64) });
                off += n as u64;
            }
            match writes.next().await {
                Some(written) => t.add(written.map_err(describe)?),
                None => return Ok(()),
            }
        }
    }
}

/// The file's permission bits, to give the uploaded copy. Windows files have none: the server
/// applies its default (umask), as `scp` from Windows does.
#[cfg(unix)]
async fn local_mode(file: &tokio::fs::File) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    let meta = file.metadata().await.ok()?;
    Some(meta.permissions().mode() & 0o777)
}

#[cfg(not(unix))]
async fn local_mode(_file: &tokio::fs::File) -> Option<u32> {
    None
}

fn remote_path(base: &str, rel: &Path) -> String {
    rel.components().fold(base.to_owned(), |acc, c| {
        join_remote(&acc, &c.as_os_str().to_string_lossy())
    })
}

fn walk_local(
    dir: &Path,
    rel: PathBuf,
    files: &mut Vec<(PathBuf, u64)>,
    dirs: &mut Vec<PathBuf>,
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(SftpFailure::Failed("Folders are nested too deeply.".into()));
    }
    let read = std::fs::read_dir(dir).map_err(|e| io_failure("Could not read", dir, e))?;
    for item in read {
        let item = item.map_err(|e| io_failure("Could not read", dir, e))?;
        let name = item.file_name();
        if name == ".DS_Store" {
            continue;
        }
        let child = rel.join(&name);
        // Follow links to files; don't descend into linked folders (loops).
        let Ok(meta) = std::fs::metadata(item.path()) else {
            continue;
        };
        let is_link = item.file_type().is_ok_and(|t| t.is_symlink());
        if meta.is_dir() {
            if !is_link {
                dirs.push(child.clone());
                walk_local(&item.path(), child, files, dirs, depth + 1)?;
            }
        } else if meta.is_file() {
            files.push((child, meta.len()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_paths() {
        assert_eq!(join_remote("/", "a"), "/a");
        assert_eq!(join_remote("/home/me", "a b"), "/home/me/a b");
        assert_eq!(remote_name("/home/me/file.txt"), "file.txt");
        assert_eq!(remote_name("/home/me/dir/"), "dir");
        assert_eq!(
            remote_path("/srv/up", Path::new("a/b/c.txt")),
            "/srv/up/a/b/c.txt"
        );
    }
}
