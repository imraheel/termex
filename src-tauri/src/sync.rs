//! Sync through a GitHub Gist: setup, the background loop, and the bridge between synced
//! items and Termex's own files.
//!
//! Synced: profiles and groups, imported color schemes, the Terminal / Window & Tabs /
//! Keyboard Shortcuts / Updates settings and, if turned on, saved SSH passwords and key
//! passphrases. Not synced: shell settings, vault settings, open tabs (they belong to a Mac).
//!
//! Kept on this Mac: `sync.json` (gist id, options, what was last synced as keyed hashes) and,
//! in the Keychain, the GitHub token and the sync key (never the passphrase).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use termex_config::{Group, Profile, ProfilesFile, Settings};
use termex_secrets::{KdfParams, SecretStore};
use termex_sync::{
    Change, Crypto, Found, GistBackend, GitHub, Hasher, LocalData, Meta, Report, Round, Snapshot,
    SyncBackend, SyncError, SyncState,
};
use tokio::sync::Notify;
use zeroize::Zeroizing;

use crate::commands::{CmdResult, CommandError};
use crate::config::AppConfig;
use crate::profiles::ProfileStore;
use crate::ssh::Secrets;

/// Keychain entries (service "Termex").
const TOKEN_ENTRY: &str = "sync-github-token";
const KEY_ENTRY: &str = "sync-key";

const STATUS_EVENT: &str = "sync-status";
const APPLIED_EVENT: &str = "sync-applied";

/// Wait this long after the last local change before syncing.
const DEBOUNCE: Duration = Duration::from_secs(10);
/// Check for changes from other devices this often.
const PERIOD: Duration = Duration::from_secs(10 * 60);
const MAX_BACKOFF: Duration = Duration::from_secs(15 * 60);
const MIN_PASSPHRASE: usize = 8;

/// Settings sections that follow you between devices (both platforms' shortcuts: each device
/// uses its own and passes the other's along).
const SYNCED_SETTINGS: &[&str] = &[
    "terminal",
    "behavior",
    "shortcuts",
    "shortcuts_windows",
    "updates",
];
/// Only SSH secrets are synced (not the sync token, nor the vault's remembered password).
const SYNCED_SECRET_PREFIXES: &[&str] = &["ssh-password:", "ssh-passphrase:"];

/// `sync.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SyncFile {
    gist_id: Option<String>,
    /// GitHub account, for display.
    login: Option<String>,
    device: Option<String>,
    include_secrets: bool,
    #[serde(flatten)]
    state: SyncState,
}

/// Kept in the Keychain: the sync key and this Mac's fingerprint key.
#[derive(Serialize, Deserialize)]
struct Keys {
    crypto: String,
    hash_key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    Off,
    Idle,
    Syncing,
    Error,
    /// The passphrase is needed (new Mac, or changed on another device).
    Passphrase,
    /// GitHub refused the token.
    Token,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    phase: Phase,
    login: Option<String>,
    gist_id: Option<String>,
    device: String,
    include_secrets: bool,
    last_sync: Option<i64>,
    error: Option<String>,
    report: Option<Report>,
}

struct Runtime {
    phase: Phase,
    error: Option<String>,
    report: Option<Report>,
}

pub struct SyncService {
    path: Option<std::path::PathBuf>,
    file: Mutex<SyncFile>,
    runtime: Mutex<Runtime>,
    /// One sync (or setup step) at a time.
    running: tokio::sync::Mutex<()>,
    wake: Notify,
}

impl SyncService {
    pub fn load(paths: Option<&termex_config::Paths>) -> Self {
        let path = paths.map(|p| p.sync());
        let file: SyncFile = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let phase = if file.gist_id.is_some() {
            Phase::Idle
        } else {
            Phase::Off
        };
        Self {
            path,
            file: Mutex::new(file),
            runtime: Mutex::new(Runtime {
                phase,
                error: None,
                report: None,
            }),
            running: tokio::sync::Mutex::new(()),
            wake: Notify::new(),
        }
    }

    fn configured(&self) -> bool {
        self.file.lock().gist_id.is_some()
    }

    fn save(&self, file: &SyncFile) -> CmdResult {
        *self.file.lock() = file.clone();
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(other)?;
        }
        let data = serde_json::to_vec_pretty(file).map_err(other)?;
        termex_config::write_atomic(path, &data).map_err(other)
    }

    fn status(&self) -> SyncStatus {
        let f = self.file.lock();
        let r = self.runtime.lock();
        SyncStatus {
            phase: r.phase,
            login: f.login.clone(),
            gist_id: f.gist_id.clone(),
            device: f.device.clone().unwrap_or_else(device_name),
            include_secrets: f.include_secrets,
            last_sync: f.state.last_sync,
            error: r.error.clone(),
            report: r.report.clone(),
        }
    }

    fn set_phase(&self, app: &AppHandle, phase: Phase, error: Option<String>) {
        {
            let mut r = self.runtime.lock();
            r.phase = phase;
            r.error = error;
        }
        let _ = app.emit(STATUS_EVENT, self.status());
    }
}

fn other(e: impl std::fmt::Display) -> CommandError {
    CommandError::Other(e.to_string())
}

fn sync_err(e: SyncError) -> CommandError {
    CommandError::Other(e.to_string())
}

/// Something synced changed on this Mac: sync shortly.
pub fn changed(app: &AppHandle) {
    let svc = app.state::<SyncService>();
    if svc.configured() {
        svc.wake.notify_one();
    }
}

/// The name other devices see in conflict reports.
#[cfg(target_os = "macos")]
fn device_name() -> String {
    std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mac".into())
}

#[cfg(not(target_os = "macos"))]
fn device_name() -> String {
    ["COMPUTERNAME", "HOSTNAME"]
        .into_iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "PC".into())
}

// ---- Keychain

fn keychain(app: &AppHandle) -> std::sync::Arc<dyn SecretStore> {
    app.state::<Secrets>().0.keychain().clone()
}

fn load_token(app: &AppHandle) -> Result<Zeroizing<String>, SyncError> {
    match keychain(app).get(TOKEN_ENTRY) {
        Ok(Some(t)) => Ok(Zeroizing::new(t)),
        Ok(None) => Err(SyncError::Auth),
        Err(e) => Err(SyncError::Local(e.to_string())),
    }
}

fn load_keys(app: &AppHandle) -> Result<(Crypto, Hasher, String), SyncError> {
    // (sync key, fingerprint hasher, fingerprint key)
    let stored = match keychain(app).get(KEY_ENTRY) {
        Ok(Some(s)) => Zeroizing::new(s),
        Ok(None) => return Err(SyncError::NeedPassphrase),
        Err(e) => return Err(SyncError::Local(e.to_string())),
    };
    let keys: Keys = serde_json::from_str(&stored).map_err(|_| SyncError::NeedPassphrase)?;
    let crypto = Crypto::import(&keys.crypto).map_err(|_| SyncError::NeedPassphrase)?;
    Ok((crypto, Hasher::new(keys.hash_key.as_bytes()), keys.hash_key))
}

fn store_keys(app: &AppHandle, crypto: &Crypto, hash_key: &str) -> CmdResult {
    let keys = Zeroizing::new(
        serde_json::to_string(&Keys {
            crypto: crypto.export().to_string(),
            hash_key: hash_key.to_owned(),
        })
        .map_err(other)?,
    );
    keychain(app).set(KEY_ENTRY, &keys).map_err(other)
}

fn new_hash_key() -> String {
    let bytes = termex_secrets::crypto::random_salt();
    let more = termex_secrets::crypto::random_salt();
    bytes
        .iter()
        .chain(&more)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Argon2id takes about half a second: keep it off the async threads.
async fn derive(passphrase: String, meta: Meta) -> Result<Crypto, SyncError> {
    let passphrase = Zeroizing::new(passphrase);
    tauri::async_runtime::spawn_blocking(move || Crypto::derive(&passphrase, meta))
        .await
        .map_err(|e| SyncError::Local(e.to_string()))?
}

// ---- Local data

struct AppData {
    app: AppHandle,
    include_secrets: bool,
}

fn item_key(kind: &str, id: &str) -> String {
    format!("{kind}:{id}")
}

fn synced_secret(key: &str) -> bool {
    SYNCED_SECRET_PREFIXES.iter().any(|p| key.starts_with(p))
}

impl LocalData for AppData {
    fn snapshot(&self, secret_keys: &BTreeSet<String>) -> Result<Snapshot, SyncError> {
        let mut values = BTreeMap::new();

        let file = self.app.state::<ProfileStore>().snapshot();
        for g in &file.groups {
            values.insert(item_key("group", &g.id), to_json(g)?);
        }
        for p in &file.profiles {
            values.insert(item_key("profile", &p.id), to_json(p)?);
        }

        let config = self.app.state::<AppConfig>();
        for scheme in config.color_schemes() {
            if let Some(id) = scheme.get("id").and_then(Value::as_str) {
                values.insert(item_key("scheme", id), scheme.clone());
            }
        }
        let settings = to_json(&config.settings())?;
        for section in SYNCED_SETTINGS {
            if let Some(v) = settings.get(section) {
                values.insert(item_key("settings", section), v.clone());
            }
        }

        let mut secrets_readable = false;
        if self.include_secrets {
            let secrets = self.app.state::<Secrets>().0.clone();
            // While the vault is locked its secrets can't be read: leave them out this time.
            secrets_readable = secrets.vault().is_none_or(|v| v.is_unlocked());
            if secrets_readable {
                let mut keys: BTreeSet<String> = self
                    .app
                    .state::<ProfileStore>()
                    .all_targets()
                    .iter()
                    .flat_map(crate::ssh::secret_keys_for)
                    .collect();
                keys.extend(
                    secret_keys
                        .iter()
                        .filter_map(|k| k.strip_prefix("secret:").map(str::to_owned)),
                );
                for key in keys.into_iter().filter(|k| synced_secret(k)) {
                    match secrets.get(&key) {
                        Ok(Some(v)) => {
                            values.insert(item_key("secret", &key), Value::String(v));
                        }
                        Ok(None) => {}
                        Err(e) => {
                            tracing::warn!(error = %e, "sync: saved passwords unreadable; skipping them");
                            values.retain(|k, _| !k.starts_with("secret:"));
                            secrets_readable = false;
                            break;
                        }
                    }
                }
            }
        }
        Ok(Snapshot {
            values,
            secrets_readable,
        })
    }

    fn apply(&self, changes: &BTreeMap<String, Change>) -> Result<(), SyncError> {
        let local = |e: CommandError| SyncError::Local(e.to_string());
        let mut by_kind: BTreeMap<&str, Vec<(&str, &Change)>> = BTreeMap::new();
        for (key, change) in changes {
            if let Some((kind, id)) = key.split_once(':') {
                by_kind.entry(kind).or_default().push((id, change));
            }
        }
        let mut applied: Vec<&str> = Vec::new();

        if by_kind.contains_key("profile") || by_kind.contains_key("group") {
            let store = self.app.state::<ProfileStore>();
            let mut file: ProfilesFile = store.snapshot();
            for (id, change) in by_kind.get("group").into_iter().flatten() {
                file.groups.retain(|g| g.id != *id);
                if let Change::Set(v) = change {
                    match serde_json::from_value::<Group>(v.clone()) {
                        Ok(g) if g.id == *id => file.groups.push(g),
                        _ => tracing::warn!(id, "sync: skipped an unreadable group"),
                    }
                }
            }
            for (id, change) in by_kind.get("profile").into_iter().flatten() {
                let at = file.profiles.iter().position(|p| p.id == *id);
                match change {
                    Change::Set(v) => match serde_json::from_value::<Profile>(v.clone()) {
                        Ok(p) if p.id == *id => match at {
                            Some(i) => file.profiles[i] = p,
                            None => file.profiles.push(p),
                        },
                        _ => tracing::warn!(id, "sync: skipped an unreadable profile"),
                    },
                    Change::Delete => {
                        if let Some(i) = at {
                            file.profiles.remove(i);
                        }
                    }
                }
            }
            store.save(file).map_err(local)?;
            applied.push("profiles");
        }

        let config = self.app.state::<AppConfig>();
        if let Some(list) = by_kind.get("scheme") {
            let mut schemes = config.color_schemes();
            for (id, change) in list {
                let pos = schemes
                    .iter()
                    .position(|s| s.get("id").and_then(Value::as_str) == Some(id));
                match (change, pos) {
                    (Change::Set(v), Some(i)) => schemes[i] = v.clone(),
                    (Change::Set(v), None) => schemes.push(v.clone()),
                    (Change::Delete, Some(i)) => {
                        schemes.remove(i);
                    }
                    (Change::Delete, None) => {}
                }
            }
            config.store_color_schemes(&schemes).map_err(local)?;
            applied.push("schemes");
        }

        if let Some(list) = by_kind.get("settings") {
            let mut settings = to_json(&config.settings())?;
            for (section, change) in list {
                if !SYNCED_SETTINGS.contains(section) {
                    continue;
                }
                let value = match change {
                    Change::Set(v) => v.clone(),
                    // "Deleted" settings: back to defaults.
                    Change::Delete => serde_json::to_value(Settings::default())
                        .ok()
                        .and_then(|d| d.get(section).cloned())
                        .unwrap_or(Value::Null),
                };
                settings[*section] = value;
            }
            match serde_json::from_value::<Settings>(settings) {
                Ok(s) => {
                    config.store_settings(&self.app, s).map_err(local)?;
                    applied.push("settings");
                }
                Err(e) => tracing::warn!(error = %e, "sync: skipped unreadable settings"),
            }
        }

        if let Some(list) = by_kind.get("secret") {
            let secrets = self.app.state::<Secrets>().0.clone();
            for (key, change) in list {
                if !synced_secret(key) {
                    continue;
                }
                let result = match change {
                    Change::Set(Value::String(v)) => secrets.set(key, v),
                    Change::Set(_) => continue,
                    Change::Delete => secrets.delete(key),
                };
                result.map_err(|e| SyncError::Local(e.to_string()))?;
            }
            applied.push("secrets");
        }

        if !applied.is_empty() {
            let _ = self.app.emit(APPLIED_EVENT, applied);
        }
        Ok(())
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<Value, SyncError> {
    serde_json::to_value(value).map_err(|e| SyncError::Local(e.to_string()))
}

// ---- Running a sync

fn now_ms() -> i64 {
    termex_sync::now_ms()
}

/// One sync round, if set up. Holds the single-flight lock.
async fn run(app: &AppHandle) -> Result<Report, SyncError> {
    let svc = app.state::<SyncService>();
    let _one = svc.running.lock().await;
    let file = svc.file.lock().clone();
    let Some(gist_id) = file.gist_id.clone() else {
        return Err(SyncError::Local("Sync is not set up.".into()));
    };
    svc.set_phase(app, Phase::Syncing, None);

    let result = async {
        let token = load_token(app)?;
        let (crypto, hasher, _) = load_keys(app)?;
        let backend = GistBackend {
            github: GitHub::new(&token)?,
            id: gist_id.clone(),
        };
        let local = AppData {
            app: app.clone(),
            include_secrets: file.include_secrets,
        };
        let device = file.device.clone().unwrap_or_else(device_name);
        let mut state = file.state.clone();
        let result = termex_sync::sync(
            &backend,
            &local,
            &mut state,
            &Round {
                crypto: &crypto,
                hasher: &hasher,
                device: &device,
                include_secrets: file.include_secrets,
                now: now_ms(),
            },
        )
        .await;
        // Keep the state either way (noticed changes keep their time), unless sync was
        // turned off or set up anew meanwhile.
        let mut current = svc.file.lock().clone();
        if current.gist_id.as_deref() == Some(gist_id.as_str()) {
            current.state = state;
            if let Err(e) = svc.save(&current) {
                tracing::warn!(error = %e, "could not save sync.json");
            }
        }
        result
    }
    .await;

    match &result {
        Ok(report) => {
            if report.received + report.sent > 0 || !report.conflicts.is_empty() {
                tracing::info!(
                    received = report.received,
                    sent = report.sent,
                    conflicts = report.conflicts.len(),
                    "synced"
                );
            }
            svc.runtime.lock().report = Some(report.clone());
            svc.set_phase(app, Phase::Idle, None);
        }
        Err(e) => {
            tracing::warn!(error = %e, "sync failed");
            let phase = match e {
                SyncError::NeedPassphrase
                | SyncError::PassphraseChanged
                | SyncError::WrongPassphrase => Phase::Passphrase,
                SyncError::Auth => Phase::Token,
                _ => Phase::Error,
            };
            svc.set_phase(app, phase, Some(e.to_string()));
        }
    }
    result
}

/// Problems that may go away by themselves.
fn transient(e: &SyncError) -> bool {
    matches!(
        e,
        SyncError::Network(_) | SyncError::GitHub(_) | SyncError::Busy
    )
}

/// Background syncing: at startup, after local changes (debounced), every [`PERIOD`], and
/// with growing delays while offline.
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let mut failures: u32 = 0;
        loop {
            let svc = app.state::<SyncService>();
            let blocked = matches!(
                svc.runtime.lock().phase,
                Phase::Passphrase | Phase::Token | Phase::Off
            );
            let wait = if svc.configured() && !blocked {
                match run(&app).await {
                    Ok(_) => {
                        failures = 0;
                        PERIOD
                    }
                    Err(e) if transient(&e) => {
                        failures = failures.saturating_add(1);
                        (Duration::from_secs(30) * 2u32.saturating_pow(failures - 1).min(64))
                            .min(MAX_BACKOFF)
                    }
                    Err(_) => PERIOD,
                }
            } else {
                PERIOD
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = svc.wake.notified() => {
                    // Settle: sync once changes stop for a moment.
                    loop {
                        tokio::select! {
                            _ = tokio::time::sleep(DEBOUNCE) => break,
                            _ = svc.wake.notified() => {}
                        }
                    }
                    failures = 0;
                }
            }
        }
    });
}

// ---- Commands

#[tauri::command]
pub fn sync_status(svc: State<'_, SyncService>) -> SyncStatus {
    svc.status()
}

/// GitHub's "new token" page with only the `gist` scope ticked.
const TOKEN_PAGE: &str =
    "https://github.com/settings/tokens/new?scopes=gist&description=Termex%20sync";

#[tauri::command]
pub fn sync_open_token_page() -> CmdResult {
    open_url(TOKEN_PAGE)
}

/// Open a web page in the default browser.
fn open_url(url: &str) -> CmdResult {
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
    cmd.arg(url).spawn().map(drop).map_err(other)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenCheck {
    login: String,
    /// A sync gist already in this account (set up on another Mac).
    existing: Option<Found>,
}

/// Step 1 of setup: check the token, and look for an existing sync gist.
#[tauri::command]
pub async fn sync_check_token(token: String) -> CmdResult<TokenCheck> {
    let github = GitHub::new(&token).map_err(sync_err)?;
    let login = github.login().await.map_err(sync_err)?;
    let existing = github.find().await.map_err(sync_err)?.into_iter().next();
    Ok(TokenCheck { login, existing })
}

/// Step 2: start syncing, with a new gist, or joining `gist_id` (made on another Mac).
#[tauri::command]
pub async fn sync_setup(
    app: AppHandle,
    svc: State<'_, SyncService>,
    token: String,
    passphrase: String,
    gist_id: Option<String>,
    include_secrets: bool,
) -> CmdResult<SyncStatus> {
    {
        let _one = svc.running.lock().await;
        let github = GitHub::new(&token).map_err(sync_err)?;
        let login = github.login().await.map_err(sync_err)?;
        let (crypto, id) = match gist_id {
            Some(id) => {
                let backend = GistBackend {
                    github: github.clone(),
                    id: id.clone(),
                };
                let remote = backend.fetch().await.map_err(sync_err)?;
                let meta = Meta::parse(&remote.meta).map_err(sync_err)?;
                let crypto = derive(passphrase, meta).await.map_err(sync_err)?;
                // Check the passphrase now, not at the first sync.
                if let Some(data) = &remote.data {
                    crypto.open(data).map_err(sync_err)?;
                }
                (crypto, id)
            }
            None => {
                if passphrase.chars().count() < MIN_PASSPHRASE {
                    return Err(other(format!(
                        "Use at least {MIN_PASSPHRASE} characters for the sync passphrase."
                    )));
                }
                let passphrase = Zeroizing::new(passphrase);
                let crypto = tauri::async_runtime::spawn_blocking(move || {
                    Crypto::create(&passphrase, KdfParams::DEFAULT)
                })
                .await
                .map_err(other)?
                .map_err(sync_err)?;
                let id = github
                    .create(&crypto.meta.to_json(), None)
                    .await
                    .map_err(sync_err)?;
                (crypto, id)
            }
        };
        let kc = keychain(&app);
        kc.set(TOKEN_ENTRY, token.trim()).map_err(other)?;
        store_keys(&app, &crypto, &new_hash_key())?;
        svc.save(&SyncFile {
            gist_id: Some(id),
            login: Some(login),
            device: Some(device_name()),
            include_secrets,
            state: SyncState::default(),
        })?;
        svc.runtime.lock().report = None;
        svc.set_phase(&app, Phase::Idle, None);
    }
    // The first sync's outcome shows in the status.
    let _ = run(&app).await;
    Ok(svc.status())
}

/// Enter the passphrase on a Mac that needs it (changed on another Mac, or key missing).
#[tauri::command]
pub async fn sync_unlock(
    app: AppHandle,
    svc: State<'_, SyncService>,
    passphrase: String,
) -> CmdResult<SyncStatus> {
    {
        let _one = svc.running.lock().await;
        let id = svc
            .file
            .lock()
            .gist_id
            .clone()
            .ok_or_else(|| other("Sync is not set up."))?;
        let token = load_token(&app).map_err(sync_err)?;
        let backend = GistBackend {
            github: GitHub::new(&token).map_err(sync_err)?,
            id,
        };
        let remote = backend.fetch().await.map_err(sync_err)?;
        let meta = Meta::parse(&remote.meta).map_err(sync_err)?;
        let crypto = derive(passphrase, meta).await.map_err(sync_err)?;
        if let Some(data) = &remote.data {
            crypto.open(data).map_err(sync_err)?;
        }
        // Keep this Mac's fingerprint key, so what was synced before still matches.
        let previous = keychain(&app)
            .get(KEY_ENTRY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<Keys>(&s).ok())
            .map(|k| k.hash_key);
        let hash_key = match previous {
            Some(k) => k,
            None => {
                // Without it, start over as a newly joining Mac.
                let mut f = svc.file.lock().clone();
                f.state = SyncState::default();
                svc.save(&f)?;
                new_hash_key()
            }
        };
        store_keys(&app, &crypto, &hash_key)?;
        svc.set_phase(&app, Phase::Idle, None);
    }
    let _ = run(&app).await;
    Ok(svc.status())
}

/// Replace the GitHub token (e.g. after it expired).
#[tauri::command]
pub async fn sync_set_token(
    app: AppHandle,
    svc: State<'_, SyncService>,
    token: String,
) -> CmdResult<SyncStatus> {
    let github = GitHub::new(&token).map_err(sync_err)?;
    let login = github.login().await.map_err(sync_err)?;
    keychain(&app)
        .set(TOKEN_ENTRY, token.trim())
        .map_err(other)?;
    let mut f = svc.file.lock().clone();
    f.login = Some(login);
    svc.save(&f)?;
    svc.set_phase(&app, Phase::Idle, None);
    let _ = run(&app).await;
    Ok(svc.status())
}

#[tauri::command]
pub async fn sync_now(app: AppHandle, svc: State<'_, SyncService>) -> CmdResult<SyncStatus> {
    let _ = run(&app).await;
    Ok(svc.status())
}

#[tauri::command]
pub fn sync_set_options(
    app: AppHandle,
    svc: State<'_, SyncService>,
    device: String,
    include_secrets: bool,
) -> CmdResult<SyncStatus> {
    let mut f = svc.file.lock().clone();
    let device = device.trim();
    f.device = Some(if device.is_empty() {
        device_name()
    } else {
        device.chars().take(64).collect()
    });
    let turned_on = include_secrets && !f.include_secrets;
    f.include_secrets = include_secrets;
    svc.save(&f)?;
    if turned_on {
        svc.wake.notify_one();
    }
    let _ = app.emit(STATUS_EVENT, svc.status());
    Ok(svc.status())
}

/// New passphrase: re-encrypt the gist; other Macs will ask for it.
#[tauri::command]
pub async fn sync_change_passphrase(
    app: AppHandle,
    svc: State<'_, SyncService>,
    passphrase: String,
) -> CmdResult<SyncStatus> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(other(format!(
            "Use at least {MIN_PASSPHRASE} characters for the sync passphrase."
        )));
    }
    // Bring this Mac up to date first, so nothing unsynced is left under the old key.
    run(&app).await.map_err(sync_err)?;
    let _one = svc.running.lock().await;
    let id = svc
        .file
        .lock()
        .gist_id
        .clone()
        .ok_or_else(|| other("Sync is not set up."))?;
    let token = load_token(&app).map_err(sync_err)?;
    let (old, _, hash_key) = load_keys(&app).map_err(sync_err)?;
    let backend = GistBackend {
        github: GitHub::new(&token).map_err(sync_err)?,
        id: id.clone(),
    };
    let remote = backend.fetch().await.map_err(sync_err)?;
    let bundle = remote
        .data
        .as_deref()
        .map(|d| old.open(d))
        .transpose()
        .map_err(sync_err)?;
    let passphrase = Zeroizing::new(passphrase);
    let crypto = tauri::async_runtime::spawn_blocking(move || {
        Crypto::create(&passphrase, KdfParams::DEFAULT)
    })
    .await
    .map_err(other)?
    .map_err(sync_err)?;
    let data = match &bundle {
        Some(b) => crypto.seal(b).map_err(sync_err)?,
        None => termex_sync::gist::EMPTY_DATA.to_owned(),
    };
    let version = backend
        .github
        .replace(&id, &crypto.meta.to_json(), &data)
        .await
        .map_err(sync_err)?;
    store_keys(&app, &crypto, &hash_key)?;
    let mut f = svc.file.lock().clone();
    f.state.version = Some(version);
    svc.save(&f)?;
    svc.set_phase(&app, Phase::Idle, None);
    Ok(svc.status())
}

/// Stop syncing on this Mac; with `delete_remote`, also delete the gist (for every Mac).
#[tauri::command]
pub async fn sync_disconnect(
    app: AppHandle,
    svc: State<'_, SyncService>,
    delete_remote: bool,
) -> CmdResult<SyncStatus> {
    let _one = svc.running.lock().await;
    let id = svc.file.lock().gist_id.clone();
    if let (true, Some(id)) = (delete_remote, &id) {
        let token = load_token(&app).map_err(sync_err)?;
        GitHub::new(&token)
            .map_err(sync_err)?
            .delete(id)
            .await
            .map_err(sync_err)?;
    }
    let kc = keychain(&app);
    for entry in [TOKEN_ENTRY, KEY_ENTRY] {
        if let Err(e) = kc.delete(entry) {
            tracing::warn!(error = %e, "could not remove a sync Keychain entry");
        }
    }
    svc.save(&SyncFile::default())?;
    if let Some(path) = &svc.path {
        let _ = std::fs::remove_file(path);
    }
    svc.runtime.lock().report = None;
    svc.set_phase(&app, Phase::Off, None);
    Ok(svc.status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ssh_secrets_are_synced() {
        assert!(synced_secret("ssh-password:u@h:22"));
        assert!(synced_secret("ssh-passphrase:/Users/u/.ssh/id_ed25519"));
        assert!(!synced_secret(TOKEN_ENTRY));
        assert!(!synced_secret(KEY_ENTRY));
        assert!(!synced_secret("vault-master-password"));
    }

    #[test]
    fn sync_file_round_trip() {
        let mut f = SyncFile {
            gist_id: Some("abc".into()),
            include_secrets: true,
            ..Default::default()
        };
        f.state.base.insert("profile:1".into(), "h".into());
        f.state.last_sync = Some(5);
        let text = serde_json::to_string(&f).unwrap();
        let back: SyncFile = serde_json::from_str(&text).unwrap();
        assert_eq!(back.gist_id.as_deref(), Some("abc"));
        assert_eq!(back.state, f.state);
        // Older or partial files load with defaults.
        let partial: SyncFile = serde_json::from_str(r#"{"gist_id":"x"}"#).unwrap();
        assert!(partial.state.base.is_empty() && !partial.include_secrets);
    }

    #[test]
    fn synced_settings_sections_exist() {
        let v = serde_json::to_value(Settings::default()).unwrap();
        for s in SYNCED_SETTINGS {
            assert!(v.get(s).is_some(), "{s}");
        }
        for s in ["shell", "vault", "dev"] {
            assert!(!SYNCED_SETTINGS.contains(&s));
        }
    }
}
