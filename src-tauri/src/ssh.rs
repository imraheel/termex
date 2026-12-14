//! SSH commands. Prompts (host keys, passwords) are a round trip: the connection task sends a
//! `prompt` event on the pane's event channel and waits until the UI calls `ssh_prompt_reply`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use serde::Serialize;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};
use termex_secrets::{Keychain, SecretError, SecretStore, Vault};
use termex_session::{SessionId, SessionManager};
use termex_ssh::{
    ConnectionPool, ConnectionRef, PromptRequest, PromptResponse, Prompter, SshOptions, SshTarget,
    spawn_ssh,
};
use tokio::sync::oneshot;

use crate::commands::{CmdResult, CommandError, SessionEvent};

/// Prompts waiting for an answer from the UI.
#[derive(Default)]
pub struct Prompts {
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<PromptResponse>>>,
}

/// Removes a prompt from `pending` when its connection stops waiting (answered, or the
/// connection was closed while the dialog was open).
struct PendingGuard {
    prompts: Arc<Prompts>,
    id: u64,
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        self.prompts.pending.lock().remove(&self.id);
    }
}

fn prompter(prompts: Arc<Prompts>, events: Channel<SessionEvent>) -> Prompter {
    Arc::new(move |request: PromptRequest| {
        let prompts = prompts.clone();
        let events = events.clone();
        Box::pin(async move {
            let id = prompts.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            let (tx, rx) = oneshot::channel();
            prompts.pending.lock().insert(id, tx);
            let _guard = PendingGuard { prompts, id };
            if events.send(SessionEvent::Prompt { id, request }).is_err() {
                return PromptResponse::Cancel;
            }
            rx.await.unwrap_or(PromptResponse::Cancel)
        })
    })
}

/// Each SSH session's connection, so a split pane can open its shell on it instead of
/// logging in again.
#[derive(Default)]
pub struct Connections(Mutex<HashMap<SessionId, ConnectionRef>>);

impl Connections {
    pub fn get(&self, session: SessionId) -> Option<ConnectionRef> {
        self.0.lock().get(&session).cloned()
    }
}

/// Jump host connections shared by all sessions (one bastion login for many tabs).
#[derive(Default)]
pub struct JumpPool(ConnectionPool);

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Saved passwords and passphrases: the macOS Keychain, or the vault once it's set up.
pub struct Secrets(pub Arc<termex_secrets::Secrets>);

impl Secrets {
    pub fn load(paths: Option<&termex_config::Paths>) -> Self {
        let vault = paths
            .map(|p| Arc::new(Vault::new(p.vault())))
            .filter(|v| v.exists());
        Self(Arc::new(termex_secrets::Secrets::new(
            Arc::new(Keychain),
            vault,
        )))
    }
}

/// Every Keychain/vault key that `target` (and its jump hosts) may use.
pub fn secret_keys_for(target: &SshTarget) -> Vec<String> {
    let opts = SshOptions::from_home(&home());
    let r = termex_ssh::resolve(target, opts.ssh_config.as_deref(), &opts.default_identities);
    r.jump
        .iter()
        .chain(std::iter::once(&r))
        .flat_map(|hop| {
            std::iter::once(termex_ssh::password_key(&hop.user, &hop.alias, hop.port)).chain(
                hop.identity_files
                    .iter()
                    .map(|f| termex_ssh::passphrase_key(&f.display().to_string())),
            )
        })
        .collect()
}

/// Keychain key of the password for `target`'s final host (after ~/.ssh/config).
pub fn password_key_for(target: &SshTarget) -> String {
    let opts = SshOptions::from_home(&home());
    let r = termex_ssh::resolve(target, opts.ssh_config.as_deref(), &opts.default_identities);
    termex_ssh::password_key(&r.user, &r.alias, r.port)
}

/// Run a Keychain/vault call off the async threads (macOS may show an "allow access" dialog;
/// the vault may run its key derivation).
pub async fn blocking<T: Send + 'static, E: std::fmt::Display + Send + 'static>(
    store: &Secrets,
    f: impl FnOnce(&termex_secrets::Secrets) -> Result<T, E> + Send + 'static,
) -> CmdResult<T> {
    let store = store.0.clone();
    tokio::task::spawn_blocking(move || f(&store))
        .await
        .map_err(|e| CommandError::Other(e.to_string()))?
        .map_err(|e| CommandError::Other(e.to_string()))
}

/// A store that answers one key from memory (a password typed in the profile editor but not
/// saved yet) and passes everything else through.
struct WithPassword {
    key: String,
    password: String,
    inner: Arc<dyn SecretStore>,
}

impl SecretStore for WithPassword {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        if key == self.key {
            return Ok(Some(self.password.clone()));
        }
        self.inner.get(key)
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.inner.set(key, secret)
    }
    fn delete(&self, key: &str) -> Result<(), SecretError> {
        self.inner.delete(key)
    }
}

fn ssh_options(pool: &JumpPool, secrets: &Secrets, cols: u16, rows: u16) -> SshOptions {
    let mut env = Vec::new();
    // Like OpenSSH's default `SendEnv LANG LC_*`, so remote programs get UTF-8.
    let lang = std::env::var("LANG").unwrap_or_else(|_| "en_US.UTF-8".into());
    env.push(("LANG".into(), lang));
    SshOptions {
        cols,
        rows,
        env,
        pool: pool.0.clone(),
        secrets: secrets.0.clone(),
        can_save_secrets: true,
        ..SshOptions::from_home(&home())
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn session_open_ssh(
    sessions: State<'_, Arc<SessionManager>>,
    prompts: State<'_, Arc<Prompts>>,
    connections: State<'_, Connections>,
    pool: State<'_, JumpPool>,
    secrets: State<'_, Secrets>,
    target: SshTarget,
    // Open the shell on this session's connection when possible (no second login).
    share_with: Option<SessionId>,
    cols: u16,
    rows: u16,
    output: Channel<InvokeResponseBody>,
    events: Channel<SessionEvent>,
) -> CmdResult<SessionId> {
    if target.host.trim().is_empty() {
        return Err(CommandError::Other("missing host".into()));
    }
    let label = target.label();
    let reuse = {
        let mut map = connections.0.lock();
        // Forget sessions that have ended.
        map.retain(|id, _| sessions.info(id).is_ok());
        share_with.and_then(|id| map.get(&id).cloned())
    };
    let spawned = spawn_ssh(
        target,
        ssh_options(&pool, &secrets, cols, rows),
        prompter(prompts.inner().clone(), events.clone()),
        reuse,
    );
    let id = sessions.insert(
        spawned.session,
        move |data: Vec<u8>| output.send(InvokeResponseBody::Raw(data)).is_ok(),
        move |exit| {
            let _ = events.send(SessionEvent::Exited {
                code: exit.code,
                message: exit.message,
            });
        },
    );
    connections.0.lock().insert(id, spawned.connection);
    tracing::info!(%id, target = %label, shared = share_with.is_some(), "ssh session opened");
    Ok(id)
}

#[tauri::command]
pub fn ssh_prompt_reply(prompts: State<'_, Arc<Prompts>>, id: u64, response: PromptResponse) {
    if let Some(tx) = prompts.pending.lock().remove(&id) {
        let _ = tx.send(response);
    }
}

#[derive(Debug, Serialize)]
pub struct ParsedTarget {
    target: SshTarget,
    /// e.g. `deploy@web (10.0.0.5:2200)`, showing what ~/.ssh/config resolves it to.
    summary: String,
}

/// Validate what the user typed in the connect dialog and preview where it will connect.
#[tauri::command]
pub fn ssh_parse_target(input: String) -> CmdResult<ParsedTarget> {
    let target = SshTarget::parse(&input).map_err(|e| CommandError::Other(e.to_string()))?;
    let opts = SshOptions::from_home(&home());
    let r = termex_ssh::resolve(
        &target,
        opts.ssh_config.as_deref(),
        &opts.default_identities,
    );
    Ok(ParsedTarget {
        summary: summarize(&r),
        target,
    })
}

/// e.g. `deploy@web (10.0.0.5:2200) via bastion`.
pub fn summarize(r: &termex_ssh::Resolved) -> String {
    let mut s = r.label();
    if r.host != r.alias || r.port != 22 {
        s.push_str(&format!(" ({}:{})", r.host, r.port));
    }
    if !r.jump.is_empty() {
        let hops: Vec<_> = r.jump.iter().map(|h| h.alias.as_str()).collect();
        s.push_str(&format!(" via {}", hops.join(" → ")));
    }
    s
}

/// Connect and log in without opening a shell ("Test connection" in the profile editor).
/// Prompts arrive on `events` like for a session. `password`: typed in the editor, not saved
/// yet; tried as if it were.
#[tauri::command]
pub async fn ssh_test(
    prompts: State<'_, Arc<Prompts>>,
    pool: State<'_, JumpPool>,
    secrets: State<'_, Secrets>,
    target: SshTarget,
    password: Option<String>,
    events: Channel<SessionEvent>,
) -> CmdResult<Vec<String>> {
    let mut options = ssh_options(&pool, &secrets, 80, 24);
    if let Some(password) = password.filter(|p| !p.is_empty()) {
        options.secrets = Arc::new(WithPassword {
            key: password_key_for(&target),
            password,
            inner: secrets.0.clone(),
        });
    }
    termex_ssh::test_connection(target, options, prompter(prompts.inner().clone(), events))
        .await
        .map_err(CommandError::Other)
}

/// Host aliases from `~/.ssh/config`, for suggestions.
#[tauri::command]
pub fn ssh_config_hosts() -> Vec<String> {
    termex_ssh::config_hosts(&home().join(".ssh/config"))
}
