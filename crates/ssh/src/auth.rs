//! Authentication, in OpenSSH's order: agent keys, key files, keyboard-interactive, password.
//! Methods the server doesn't offer are skipped; "partial success" (e.g. key + one-time code)
//! carries on with the remaining methods.
//!
//! Saved passwords and key passphrases (the [`SecretStore`]) are tried before asking; the
//! user's answer is saved once it has worked, if they asked for that.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use russh::MethodKind;
use russh::client::{self, AuthResult, KeyboardInteractiveAuthResponse};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::AgentClient;
use russh::keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey};

use termex_secrets::{SecretStore, passphrase_key, password_key};

use crate::hostkey::ClientHandler;
use crate::output::Output;
use crate::{AuthMethod, KeyboardPrompt, PromptRequest, PromptResponse, Prompter, Resolved};

const MAX_SECRET_ATTEMPTS: u32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("authentication cancelled")]
    Cancelled,
    #[error("authentication failed (tried: {})", if .tried.is_empty() { "nothing the server accepts".to_string() } else { .tried.join(", ") })]
    Failed { tried: Vec<&'static str> },
    #[error(transparent)]
    Ssh(#[from] russh::Error),
}

type Handle = client::Handle<ClientHandler>;

/// Methods the server will still accept, updated after every failure.
struct Methods(Vec<MethodKind>);

impl Methods {
    fn allows(&self, m: MethodKind) -> bool {
        self.0.contains(&m)
    }
}

enum Step {
    Done,
    /// Keep going with the next method; the server's remaining methods may have changed.
    Next,
}

fn apply(result: AuthResult, methods: &mut Methods) -> Step {
    match result {
        AuthResult::Success => Step::Done,
        AuthResult::Failure {
            remaining_methods, ..
        } => {
            methods.0 = remaining_methods.to_vec();
            Step::Next
        }
    }
}

pub struct AuthContext<'a> {
    pub target: &'a Resolved,
    pub prompter: &'a Prompter,
    pub use_agent: bool,
    pub secrets: Arc<dyn SecretStore>,
    /// Offer "Save password" in prompts.
    pub can_save: bool,
    /// The terminal, for instructions the server sends without a question.
    pub(crate) out: &'a Output,
}

impl AuthContext<'_> {
    fn password_key(&self) -> String {
        password_key(&self.target.user, &self.target.alias, self.target.port)
    }

    /// Keychain calls can block (e.g. macOS asking whether to allow access): run them off
    /// the async threads. Errors are logged and treated as "nothing saved".
    async fn saved(&self, key: String) -> Option<String> {
        let store = self.secrets.clone();
        let k = key.clone();
        match tokio::task::spawn_blocking(move || store.get(&k)).await {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                tracing::warn!(%key, error = %e, "could not read saved secret");
                None
            }
            Err(_) => None,
        }
    }

    async fn save(&self, key: String, secret: String) {
        let store = self.secrets.clone();
        let result = tokio::task::spawn_blocking(move || store.set(&key, &secret)).await;
        if let Ok(Err(e)) = result {
            tracing::warn!(error = %e, "could not save secret");
        }
    }
}

/// A password typed by the user, to remember once it has worked.
struct ToSave(Option<String>);

/// Returns the name of the method that completed authentication.
pub async fn authenticate(
    handle: &mut Handle,
    ctx: &AuthContext<'_>,
) -> Result<&'static str, AuthError> {
    let user = ctx.target.user.as_str();
    let mut tried: Vec<&'static str> = Vec::new();

    // "none" succeeds on some servers and otherwise tells us which methods are allowed.
    let mut methods = match handle.authenticate_none(user).await? {
        AuthResult::Success => return Ok("none"),
        AuthResult::Failure {
            remaining_methods, ..
        } => Methods(remaining_methods.to_vec()),
    };

    let chosen = ctx.target.auth;
    let want = |m: AuthMethod| chosen == AuthMethod::Auto || chosen == m;

    if methods.allows(MethodKind::PublicKey)
        && (want(AuthMethod::Agent) || want(AuthMethod::PublicKey))
    {
        let rsa_hash = handle.best_supported_rsa_hash().await?.flatten();
        let mut offered: HashSet<Vec<u8>> = HashSet::new();

        // IdentitiesOnly limits agent keys, unless the agent was chosen explicitly.
        if want(AuthMethod::Agent)
            && ctx.use_agent
            && (!ctx.target.identities_only || chosen == AuthMethod::Agent)
        {
            if let Step::Done = try_agent(
                handle,
                user,
                rsa_hash,
                &mut methods,
                &mut offered,
                &mut tried,
            )
            .await?
            {
                return Ok("publickey (agent)");
            }
        }
        let files: &[_] = if want(AuthMethod::PublicKey) {
            &ctx.target.identity_files
        } else {
            &[]
        };
        for path in files {
            if !methods.allows(MethodKind::PublicKey) {
                break;
            }
            if let Step::Done = try_key_file(
                handle,
                ctx,
                path,
                rsa_hash,
                &mut methods,
                &mut offered,
                &mut tried,
            )
            .await?
            {
                return Ok("publickey");
            }
        }
    }

    // A saved password goes first, before keyboard-interactive would ask for it.
    let saved_password = if want(AuthMethod::Password) || want(AuthMethod::KeyboardInteractive) {
        ctx.saved(ctx.password_key()).await
    } else {
        None
    };
    let mut saved_rejected = false;
    if let Some(password) = &saved_password {
        if methods.allows(MethodKind::Password) && want(AuthMethod::Password) {
            tried.push("password");
            match apply(
                handle.authenticate_password(user, password.clone()).await?,
                &mut methods,
            ) {
                Step::Done => return Ok("saved password"),
                Step::Next => saved_rejected = true,
            }
        }
    }

    if methods.allows(MethodKind::KeyboardInteractive) && want(AuthMethod::KeyboardInteractive) {
        tried.push("keyboard-interactive");
        // Answer a lone password question with the saved password, unless it already failed.
        let saved = saved_password.as_deref().filter(|_| !saved_rejected);
        let mut to_save = ToSave(None);
        if let Step::Done =
            keyboard_interactive(handle, ctx, &mut methods, saved, &mut to_save).await?
        {
            if let Some(password) = to_save.0 {
                ctx.save(ctx.password_key(), password).await;
            }
            return Ok("keyboard-interactive");
        }
    }

    if methods.allows(MethodKind::Password) && want(AuthMethod::Password) {
        tried.push("password");
        for attempt in 1..=MAX_SECRET_ATTEMPTS {
            let (password, save) = match (ctx.prompter)(PromptRequest::Password {
                user: user.into(),
                host: ctx.target.alias.clone(),
                attempt,
                saved_rejected,
                can_save: ctx.can_save,
            })
            .await
            {
                PromptResponse::Secret { value, save } => (value, save),
                _ => return Err(AuthError::Cancelled),
            };
            if let Step::Done = apply(
                handle.authenticate_password(user, password.clone()).await?,
                &mut methods,
            ) {
                if save {
                    ctx.save(ctx.password_key(), password).await;
                }
                return Ok("password");
            }
            if !methods.allows(MethodKind::Password) {
                break;
            }
        }
    }

    tried.dedup();
    Err(AuthError::Failed { tried })
}

type Agent = AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>;

/// The user's SSH agent: `SSH_AUTH_SOCK` on macOS/Linux.
#[cfg(unix)]
async fn connect_agent() -> Result<Agent, russh::keys::Error> {
    Ok(AgentClient::connect_env().await?.dynamic())
}

/// The user's SSH agent on Windows: the pipe in `SSH_AUTH_SOCK` if set, else the Windows
/// OpenSSH agent service, else Pageant (PuTTY).
#[cfg(windows)]
async fn connect_agent() -> Result<Agent, russh::keys::Error> {
    const OPENSSH_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";
    let pipe = std::env::var("SSH_AUTH_SOCK")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| OPENSSH_PIPE.into());
    match AgentClient::connect_named_pipe(&pipe).await {
        Ok(agent) => Ok(agent.dynamic()),
        Err(pipe_err) => match AgentClient::connect_pageant().await {
            Ok(agent) => Ok(agent.dynamic()),
            Err(_) => Err(pipe_err),
        },
    }
}

#[cfg(not(any(unix, windows)))]
async fn connect_agent() -> Result<Agent, russh::keys::Error> {
    Err(russh::keys::Error::AgentFailure)
}

async fn try_agent(
    handle: &mut Handle,
    user: &str,
    rsa_hash: Option<HashAlg>,
    methods: &mut Methods,
    offered: &mut HashSet<Vec<u8>>,
    tried: &mut Vec<&'static str>,
) -> Result<Step, AuthError> {
    let mut agent = match connect_agent().await {
        Ok(a) => a,
        Err(e) => {
            tracing::debug!(error = %e, "no SSH agent available");
            return Ok(Step::Next);
        }
    };
    if let Some(binding) = handle.agent_session_binding() {
        // Only OpenSSH's agent knows this extension; others simply refuse it.
        if let Err(e) = agent.bind_session(binding, false).await {
            tracing::debug!(error = %e, "agent session binding not supported");
        }
    }
    let identities = match agent.request_identities().await {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!(error = %e, "could not list SSH agent keys");
            return Ok(Step::Next);
        }
    };
    for identity in identities {
        let AgentIdentity::PublicKey { key, .. } = identity else {
            continue; // certificates: not supported yet
        };
        offered.insert(key_id(&key));
        tried.push("publickey");
        let result = match handle
            .authenticate_publickey_with(user, key, rsa_hash, &mut agent)
            .await
        {
            Ok(r) => r,
            Err(russh::AgentAuthError::Send(_)) => {
                return Err(AuthError::Ssh(russh::Error::SendError));
            }
            // The agent refused to sign with this key (e.g. confirmation declined): try the next.
            Err(russh::AgentAuthError::Key(e)) => {
                tracing::debug!(error = %e, "agent could not sign");
                continue;
            }
        };
        if let Step::Done = apply(result, methods) {
            return Ok(Step::Done);
        }
        if !methods.allows(MethodKind::PublicKey) {
            break;
        }
    }
    Ok(Step::Next)
}

async fn try_key_file(
    handle: &mut Handle,
    ctx: &AuthContext<'_>,
    path: &Path,
    rsa_hash: Option<HashAlg>,
    methods: &mut Methods,
    offered: &mut HashSet<Vec<u8>>,
    tried: &mut Vec<&'static str>,
) -> Result<Step, AuthError> {
    if !path.is_file() {
        return Ok(Step::Next);
    }
    // Skip keys the agent already offered (common: the same key loaded into the agent).
    if let Some(public) = read_public_key(path) {
        if offered.contains(&key_id(&public)) {
            return Ok(Step::Next);
        }
    }
    let key = match load_key(path, ctx).await? {
        Some(k) => k,
        None => return Ok(Step::Next),
    };
    if !offered.insert(key_id(key.public_key())) {
        return Ok(Step::Next);
    }
    tried.push("publickey");
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa_hash);
    Ok(apply(
        handle
            .authenticate_publickey(ctx.target.user.as_str(), key)
            .await?,
        methods,
    ))
}

/// Load a private key, unlocking it with a saved passphrase or by asking. `None` skips the
/// key (unreadable, or the user chose not to unlock it).
async fn load_key(path: &Path, ctx: &AuthContext<'_>) -> Result<Option<PrivateKey>, AuthError> {
    match russh::keys::load_secret_key(path, None) {
        Ok(k) => return Ok(Some(k)),
        Err(russh::keys::Error::KeyIsEncrypted) => {}
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "skipping unreadable key");
            return Ok(None);
        }
    }
    let key = passphrase_key(&path.display().to_string());
    let mut saved_rejected = false;
    if let Some(passphrase) = ctx.saved(key.clone()).await {
        match russh::keys::load_secret_key(path, Some(&passphrase)) {
            Ok(k) => return Ok(Some(k)),
            Err(_) => saved_rejected = true,
        }
    }
    for attempt in 1..=MAX_SECRET_ATTEMPTS {
        let (passphrase, save) = match (ctx.prompter)(PromptRequest::Passphrase {
            key_path: path.display().to_string(),
            attempt,
            saved_rejected,
            can_save: ctx.can_save,
        })
        .await
        {
            PromptResponse::Secret { value, save } => (value, save),
            // Skipping one key isn't fatal: other methods may still work.
            _ => return Ok(None),
        };
        match russh::keys::load_secret_key(path, Some(&passphrase)) {
            Ok(k) => {
                if save {
                    ctx.save(key, passphrase).await;
                }
                return Ok(Some(k));
            }
            Err(e) => tracing::debug!(error = %e, attempt, "wrong passphrase"),
        }
    }
    Ok(None)
}

fn read_public_key(private_path: &Path) -> Option<PublicKey> {
    let mut pub_path = private_path.as_os_str().to_owned();
    pub_path.push(".pub");
    let text = std::fs::read_to_string(pub_path).ok()?;
    PublicKey::from_openssh(text.trim()).ok()
}

fn key_id(key: &PublicKey) -> Vec<u8> {
    key.key_data()
        .to_owned()
        .fingerprint(HashAlg::Sha256)
        .as_bytes()
        .to_vec()
}

/// Whether a server question is asking for the account password (not e.g. a one-time code).
fn is_password_question(prompts: &[russh::client::Prompt]) -> bool {
    matches!(prompts, [p] if !p.echo && p.prompt.to_lowercase().contains("password"))
}

async fn keyboard_interactive(
    handle: &mut Handle,
    ctx: &AuthContext<'_>,
    methods: &mut Methods,
    mut saved: Option<&str>,
    to_save: &mut ToSave,
) -> Result<Step, AuthError> {
    let user = ctx.target.user.as_str();
    let mut response = handle
        .authenticate_keyboard_interactive_start(user, None)
        .await?;
    // Servers may send several rounds (e.g. password, then a one-time code). Rounds without
    // questions don't count towards the limit, up to their own: a single sign-on server may
    // send instructions again while it waits for the user to log in.
    let (mut rounds, mut info_rounds) = (0, 0);
    // The last instructions shown, so a repeat isn't printed again.
    let mut shown: Option<(String, String)> = None;
    while rounds < 10 && info_rounds < 100 {
        match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(Step::Done),
            KeyboardInteractiveAuthResponse::Failure {
                remaining_methods, ..
            } => {
                methods.0 = remaining_methods.to_vec();
                return Ok(Step::Next);
            }
            KeyboardInteractiveAuthResponse::InfoRequest {
                name,
                instructions,
                prompts,
            } => {
                let password_question = is_password_question(&prompts);
                let answers = if prompts.is_empty() {
                    // Nothing to answer: show the instructions (e.g. a link to log in with) and
                    // reply at once, as RFC 4256 asks. The server then waits for the user.
                    info_rounds += 1;
                    let text = (name, instructions);
                    if shown.as_ref() != Some(&text) {
                        ctx.out.server_text(&text.0, &text.1).await;
                        shown = Some(text);
                    }
                    Vec::new()
                } else if let Some(password) = saved.filter(|_| password_question) {
                    // Use the saved password once; if it's wrong the server asks again.
                    saved = None;
                    vec![password.to_owned()]
                } else {
                    rounds += 1;
                    let request = PromptRequest::KeyboardInteractive {
                        user: user.into(),
                        host: ctx.target.alias.clone(),
                        name,
                        instructions,
                        prompts: prompts
                            .iter()
                            .map(|p| KeyboardPrompt {
                                text: p.prompt.clone(),
                                echo: p.echo,
                            })
                            .collect(),
                        can_save: ctx.can_save && password_question,
                    };
                    match (ctx.prompter)(request).await {
                        PromptResponse::Answers { values, save }
                            if values.len() == prompts.len() =>
                        {
                            if save && password_question {
                                to_save.0 = values.first().cloned();
                            }
                            values
                        }
                        _ => return Err(AuthError::Cancelled),
                    }
                };
                response = handle
                    .authenticate_keyboard_interactive_respond(answers)
                    .await?;
            }
        }
    }
    Ok(Step::Next)
}
