//! Saved secrets: SSH passwords and key passphrases. They live in the macOS Keychain, or, when
//! the user turns it on, in the encrypted [`Vault`]; never in plaintext in Termex's files.
//! Entries are keyed by what they unlock, so every profile or quick connect to the same
//! `user@host:port` shares the saved password.

pub mod crypto;
mod vault;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub use vault::{KdfParams, Vault, VaultError};

/// Keychain "service" name; entries show up under it in Keychain Access.
pub const SERVICE: &str = "Termex";

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SecretError(String);

impl SecretError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError>;
    /// Removing a missing entry is not an error.
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}

impl std::fmt::Debug for dyn SecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretStore")
    }
}

/// Key for an SSH login password. `host` is the name as entered (alias), like known_hosts.
pub fn password_key(user: &str, host: &str, port: u16) -> String {
    format!("ssh-password:{user}@{host}:{port}")
}

/// Key for a private key file's passphrase.
pub fn passphrase_key(key_path: &str) -> String {
    format!("ssh-passphrase:{key_path}")
}

/// The macOS Keychain (login keychain).
#[derive(Default)]
pub struct Keychain;

impl Keychain {
    fn entry(key: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, key).map_err(keychain_error)
    }
}

impl SecretStore for Keychain {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        match Self::entry(key)?.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(keychain_error(e)),
        }
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        Self::entry(key)?
            .set_password(secret)
            .map_err(keychain_error)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(keychain_error(e)),
        }
    }
}

fn keychain_error(e: keyring::Error) -> SecretError {
    SecretError(format!("{KEYCHAIN_NAME}: {e}"))
}

/// What the system's password store is called, for messages.
pub const KEYCHAIN_NAME: &str = if cfg!(windows) {
    "Windows Credential Manager"
} else {
    "Keychain"
};

/// Where the app's secrets go: the vault when one is set up, otherwise the Keychain.
///
/// With a vault, secrets saved earlier in the Keychain still work: they're read from there
/// and moved into the vault (while it's unlocked) the first time they're used. While the vault
/// is locked only the Keychain is read, and nothing can be saved.
pub struct Secrets {
    keychain: Arc<dyn SecretStore>,
    vault: Mutex<Option<Arc<Vault>>>,
}

impl Secrets {
    pub fn new(keychain: Arc<dyn SecretStore>, vault: Option<Arc<Vault>>) -> Self {
        Self {
            keychain,
            vault: Mutex::new(vault),
        }
    }

    pub fn vault(&self) -> Option<Arc<Vault>> {
        self.vault.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_vault(&self, vault: Option<Arc<Vault>>) {
        *self.vault.lock().unwrap_or_else(|e| e.into_inner()) = vault;
    }

    pub fn keychain(&self) -> &Arc<dyn SecretStore> {
        &self.keychain
    }
}

impl SecretStore for Secrets {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        let Some(vault) = self.vault() else {
            return self.keychain.get(key);
        };
        if vault.is_unlocked() {
            if let Some(v) = vault.get(key)? {
                return Ok(Some(v));
            }
        }
        let found = self.keychain.get(key)?;
        if let Some(v) = &found {
            if vault.is_unlocked() && vault.set(key, v).is_ok() {
                // Moved into the vault; a failed removal just leaves a stale copy behind.
                let _ = self.keychain.delete(key);
            }
        }
        Ok(found)
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        match self.vault() {
            Some(vault) => {
                vault.set(key, secret)?;
                let _ = self.keychain.delete(key);
                Ok(())
            }
            None => self.keychain.set(key, secret),
        }
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        if let Some(vault) = self.vault() {
            if vault.is_unlocked() {
                vault.delete(key)?;
            }
        }
        self.keychain.delete(key)
    }
}

/// In-memory store for tests and for builds without a keychain.
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned())
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(password_key("me", "web", 22), "ssh-password:me@web:22");
        assert_eq!(passphrase_key("/k/id"), "ssh-passphrase:/k/id");
    }

    fn routed(dir: &std::path::Path) -> (Arc<MemoryStore>, Arc<Vault>, Secrets) {
        let keychain = Arc::new(MemoryStore::default());
        let vault = Arc::new(Vault::with_params(
            dir.join("vault.bin"),
            KdfParams {
                m_kib: 64,
                t: 1,
                p: 1,
            },
        ));
        let secrets = Secrets::new(keychain.clone(), None);
        (keychain, vault, secrets)
    }

    #[test]
    fn keychain_secrets_move_into_the_vault_when_used() {
        let dir = tempfile::tempdir().unwrap();
        let (keychain, vault, secrets) = routed(dir.path());
        secrets.set("a", "1").unwrap();
        assert_eq!(keychain.get("a").unwrap().as_deref(), Some("1"));

        vault.create("pw").unwrap();
        secrets.set_vault(Some(vault.clone()));
        assert_eq!(secrets.get("a").unwrap().as_deref(), Some("1"));
        assert_eq!(
            keychain.get("a").unwrap(),
            None,
            "moved out of the Keychain"
        );
        assert_eq!(vault.get("a").unwrap().as_deref(), Some("1"));

        secrets.set("b", "2").unwrap();
        assert_eq!(
            keychain.get("b").unwrap(),
            None,
            "new secrets go to the vault"
        );
    }

    #[test]
    fn locked_vault_reads_keychain_only_and_cannot_save() {
        let dir = tempfile::tempdir().unwrap();
        let (keychain, vault, secrets) = routed(dir.path());
        vault.create("pw").unwrap();
        vault.set("in-vault", "v").unwrap();
        keychain.set("old", "k").unwrap();
        secrets.set_vault(Some(vault.clone()));
        vault.lock();
        assert_eq!(secrets.get("in-vault").unwrap(), None);
        assert_eq!(secrets.get("old").unwrap().as_deref(), Some("k"));
        assert_eq!(
            keychain.get("old").unwrap().as_deref(),
            Some("k"),
            "not moved while locked"
        );
        assert!(secrets.set("new", "x").is_err());
    }

    #[test]
    fn memory_store() {
        let s = MemoryStore::default();
        assert_eq!(s.get("a").unwrap(), None);
        s.set("a", "1").unwrap();
        assert_eq!(s.get("a").unwrap().as_deref(), Some("1"));
        s.delete("a").unwrap();
        s.delete("a").unwrap();
        assert_eq!(s.get("a").unwrap(), None);
    }
}
