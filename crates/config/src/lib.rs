//! Everything Termex stores on disk (except secrets, which will live in the Keychain).
//!
//! Files live in `~/Library/Application Support/Termex/` (`%APPDATA%\Termex` on
//! Windows). Set `TERMEX_CONFIG_DIR` to use another directory (tests, dev profiles).

mod atomic;
mod profiles;
mod settings;
mod state;

use std::path::PathBuf;

pub use atomic::write_atomic;
pub use profiles::{
    Group, LoadedProfiles, PROFILES_SCHEMA_VERSION, Profile, ProfileAuth, ProfilesFile,
    ValidationError,
};
pub use settings::{
    BehaviorSettings, Bell, CursorStyle, DevSettings, LoadedSettings, SETTINGS_SCHEMA_VERSION,
    Settings, ShellSettings, TabPosition, TerminalSettings, UpdateSettings, VaultSettings,
};
pub use state::{LayoutNode, STATE_VERSION, SplitDir, SshPaneTarget, TabState, WorkspaceState};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not serialize: {0}")]
    Toml(#[from] toml::ser::Error),
    #[error("could not serialize state: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub dir: PathBuf,
}

impl Paths {
    pub fn resolve() -> Option<Self> {
        if let Some(dir) = std::env::var_os("TERMEX_CONFIG_DIR") {
            return Some(Self { dir: dir.into() });
        }
        directories::BaseDirs::new().map(|b| Self {
            dir: b.data_dir().join("Termex"),
        })
    }

    pub fn settings(&self) -> PathBuf {
        self.dir.join("settings.toml")
    }

    pub fn state(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    pub fn profiles(&self) -> PathBuf {
        self.dir.join("profiles.toml")
    }

    /// Color schemes the user imported.
    pub fn color_schemes(&self) -> PathBuf {
        self.dir.join("color-schemes.json")
    }

    /// Sync setup and state for this device (no synced values in it).
    pub fn sync(&self) -> PathBuf {
        self.dir.join("sync.json")
    }

    /// The encrypted vault (only when the user turned it on).
    pub fn vault(&self) -> PathBuf {
        self.dir.join("vault.bin")
    }
}
