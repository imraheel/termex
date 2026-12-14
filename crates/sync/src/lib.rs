//! End-to-end encrypted sync of profiles, groups, settings, color schemes and (optionally)
//! saved passwords, through one secret GitHub Gist.
//!
//! - [`model`]: what is synced, as items keyed `kind:id` (`profile:…`, `settings:terminal`…).
//! - [`merge`]: three-way merge of local and remote items against the last synced state.
//! - [`envelope`]: the two gist files: plaintext metadata and the encrypted bundle.
//! - [`engine`]: one sync round (fetch, decrypt, merge, apply, encrypt, push, retry).
//! - [`gist`]: the GitHub Gist backend.

pub mod engine;
pub mod envelope;
pub mod gist;
pub mod merge;
pub mod model;

pub use engine::{
    LocalData, PushOutcome, RemoteFiles, Report, Round, Snapshot, SyncBackend, SyncState, sync,
};
pub use envelope::{Crypto, Meta};
pub use gist::{Found, GistBackend, GitHub};
pub use merge::Change;
pub use model::{Bundle, Hasher, Item, Items};

/// What went wrong, in words the settings page can show.
#[derive(Debug, Clone, thiserror::Error)]
pub enum SyncError {
    #[error("Can't reach GitHub ({0}).")]
    Network(String),
    #[error("GitHub rejected the token. It may have expired or lack the “gist” scope.")]
    Auth,
    #[error("The sync gist no longer exists on GitHub.")]
    GistMissing,
    #[error("GitHub says: {0}")]
    GitHub(String),
    #[error("Enter the sync passphrase to sync on this Mac.")]
    NeedPassphrase,
    #[error("Wrong sync passphrase.")]
    WrongPassphrase,
    #[error("The sync passphrase was changed on another device. Enter the new passphrase.")]
    PassphraseChanged,
    #[error("The synced data is damaged or from a newer Termex ({0}).")]
    Corrupt(String),
    #[error("{0}")]
    Local(String),
    #[error("Other devices kept changing the data; try again.")]
    Busy,
}

pub type Result<T> = std::result::Result<T, SyncError>;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
