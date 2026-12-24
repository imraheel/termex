//! SSH sessions for Termex.
//!
//! [`spawn_ssh`] returns immediately with a [`SpawnedSession`]; connecting, host-key checks and
//! authentication run in a background task. Status lines are written into the terminal output,
//! and anything that needs the user (accept a host key, type a password) goes through the
//! [`Prompter`] callback, which the app turns into a dialog.

mod auth;
mod connection;
mod hostkey;
mod import;
mod output;
mod session;
pub mod sftp;
mod target;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use connection::{ConnectionPool, ConnectionRef};
pub use import::{ConfigHost, ConfigScan, scan_config};
pub use session::{SshSpawned, spawn_ssh, test_connection};
pub use target::{
    AuthMethod, ParseError, Resolved, SshTarget, config_hosts, parse_jump_list, resolve,
};
pub use termex_secrets::{MemoryStore, SecretStore, passphrase_key, password_key};

/// Connection settings that aren't part of the target.
#[derive(Debug, Clone)]
pub struct SshOptions {
    /// OpenSSH `known_hosts` file used to verify servers (and to record accepted ones).
    pub known_hosts: PathBuf,
    /// `~/.ssh/config` to resolve host aliases, users, ports and identity files. `None` skips it.
    pub ssh_config: Option<PathBuf>,
    /// Try keys held by the SSH agent (`SSH_AUTH_SOCK`).
    pub use_agent: bool,
    /// Key files to try when neither the target nor ssh config names one.
    pub default_identities: Vec<PathBuf>,
    pub connect_timeout: Duration,
    pub keepalive_interval: Duration,
    /// Unanswered keepalives before the connection is considered dead.
    pub keepalive_max: usize,
    pub term: String,
    pub cols: u16,
    pub rows: u16,
    /// Environment sent to the server (most servers only accept `LANG`/`LC_*`).
    pub env: Vec<(String, String)>,
    /// Shared jump host connections. Give every session the same pool to share them.
    pub pool: ConnectionPool,
    /// Saved passwords and key passphrases, tried before asking. The default remembers
    /// nothing between runs; the app uses the macOS Keychain.
    pub secrets: Arc<dyn SecretStore>,
    /// Whether `secrets` keeps what it's given (offers "Save password" in prompts).
    pub can_save_secrets: bool,
}

impl SshOptions {
    /// Defaults based on the user's `~/.ssh` directory, like the `ssh` command.
    pub fn from_home(home: &std::path::Path) -> Self {
        let ssh = home.join(".ssh");
        Self {
            known_hosts: ssh.join("known_hosts"),
            ssh_config: Some(ssh.join("config")),
            use_agent: true,
            default_identities: ["id_ed25519", "id_ecdsa", "id_rsa"]
                .iter()
                .map(|n| ssh.join(n))
                .collect(),
            connect_timeout: Duration::from_secs(15),
            keepalive_interval: Duration::from_secs(30),
            keepalive_max: 3,
            term: "xterm-256color".into(),
            cols: 80,
            rows: 24,
            env: Vec::new(),
            pool: ConnectionPool::default(),
            secrets: Arc::new(MemoryStore::default()),
            can_save_secrets: false,
        }
    }
}

/// Something the connection needs the user to decide or type.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PromptRequest {
    /// First connection to this server: show the fingerprint and ask whether to trust it.
    HostKeyUnknown {
        host: String,
        port: u16,
        key_type: String,
        fingerprint: String,
    },
    /// The server's key differs from the one in known_hosts. Informational: the connection is
    /// always refused; the user must remove the old key themselves if the change is expected.
    HostKeyChanged {
        host: String,
        port: u16,
        key_type: String,
        fingerprint: String,
        known_hosts: String,
        line: usize,
    },
    Password {
        user: String,
        host: String,
        /// 1 for the first try; higher after a wrong password.
        attempt: u32,
        /// A saved password was tried and the server rejected it.
        saved_rejected: bool,
        /// Offer "Save password" (answered with `Secret::save`).
        can_save: bool,
    },
    Passphrase {
        key_path: String,
        attempt: u32,
        saved_rejected: bool,
        can_save: bool,
    },
    /// Server-driven questions (often "Password:" or a one-time code).
    KeyboardInteractive {
        user: String,
        host: String,
        name: String,
        instructions: String,
        prompts: Vec<KeyboardPrompt>,
        /// The only question is a password: offer "Save password" (`Answers::save`).
        can_save: bool,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyboardPrompt {
    pub text: String,
    /// Whether typed input may be shown (false for passwords and codes).
    pub echo: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PromptResponse {
    AcceptHostKey {
        /// Record the key in known_hosts so future connections aren't asked again.
        save: bool,
    },
    Secret {
        value: String,
        /// Remember it (in `SshOptions::secrets`) once it has worked.
        #[serde(default)]
        save: bool,
    },
    Answers {
        values: Vec<String>,
        #[serde(default)]
        save: bool,
    },
    Cancel,
}

pub type PromptFuture = Pin<Box<dyn Future<Output = PromptResponse> + Send>>;

/// Asks the user something. Dropping the request (e.g. the pane closed) should resolve to
/// [`PromptResponse::Cancel`].
pub type Prompter = Arc<dyn Fn(PromptRequest) -> PromptFuture + Send + Sync>;
