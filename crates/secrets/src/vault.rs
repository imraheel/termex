//! The vault: an encrypted file (`vault.bin`) holding saved passwords and key passphrases,
//! unlocked with a master password.
//!
//! The master password is turned into a key with Argon2id; the contents are encrypted with
//! XChaCha20-Poly1305. The whole header (format version, KDF parameters, salt, nonce) is
//! authenticated too, so any change to the file, even to its parameters, is detected.
//!
//! File layout:
//! ```text
//! magic "TXVAULT\0" | version u8 | m_kib u32 | t u32 | p u32 | salt [16] | nonce [24] | ciphertext
//! ```
//! (integers little-endian). The plaintext is JSON: `{"entries": {key: secret}}`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::{SecretError, SecretStore};

const MAGIC: &[u8; 8] = b"TXVAULT\0";
const VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = 8 + 1 + 12 + SALT_LEN + NONCE_LEN;

/// Argon2id cost. Stored in each file, so it can be raised later without breaking old vaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    /// 64 MiB, 3 passes: about half a second on a laptop.
    pub const DEFAULT: Self = Self {
        m_kib: 64 * 1024,
        t: 3,
        p: 1,
    };

    /// A file could ask for absurd costs (a tampered file trying to hang or exhaust memory).
    pub(crate) fn is_sane(&self) -> bool {
        (8..=1024 * 1024).contains(&self.m_kib)
            && (1..=64).contains(&self.t)
            && (1..=16).contains(&self.p)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("The vault is locked.")]
    Locked,
    #[error("Wrong master password.")]
    WrongPassword,
    #[error("The vault file is damaged or not a Termex vault ({0}).")]
    Corrupt(&'static str),
    #[error("A vault already exists.")]
    Exists,
    #[error("No vault has been set up.")]
    Missing,
    #[error("Could not read or write the vault: {0}")]
    Io(#[from] std::io::Error),
    #[error("Vault encryption failed: {0}")]
    Crypto(String),
}

impl From<VaultError> for SecretError {
    fn from(e: VaultError) -> Self {
        SecretError::new(e.to_string())
    }
}

type Key = Zeroizing<[u8; 32]>;
type Entries = BTreeMap<String, Zeroizing<String>>;

#[derive(Serialize, Deserialize, Default)]
struct Contents {
    entries: BTreeMap<String, String>,
}

fn derive_key(password: &str, salt: &[u8; SALT_LEN], kdf: KdfParams) -> Result<Key, VaultError> {
    crate::crypto::derive_key(password, salt, kdf)
}

fn header(kdf: KdfParams, salt: &[u8; SALT_LEN], nonce: &[u8]) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER_LEN);
    h.extend_from_slice(MAGIC);
    h.push(VERSION);
    h.extend_from_slice(&kdf.m_kib.to_le_bytes());
    h.extend_from_slice(&kdf.t.to_le_bytes());
    h.extend_from_slice(&kdf.p.to_le_bytes());
    h.extend_from_slice(salt);
    h.extend_from_slice(nonce);
    h
}

/// Encrypt `entries` with `key` (fresh nonce every time).
fn seal(
    key: &Key,
    kdf: KdfParams,
    salt: &[u8; SALT_LEN],
    entries: &Entries,
) -> Result<Vec<u8>, VaultError> {
    let contents = Contents {
        entries: entries
            .iter()
            .map(|(k, v)| (k.clone(), v.to_string()))
            .collect(),
    };
    let mut plain = Zeroizing::new(
        serde_json::to_vec(&contents).map_err(|e| VaultError::Crypto(e.to_string()))?,
    );
    // The copies of the secrets inside `contents` are wiped once encrypted.
    let mut contents = contents;
    for v in contents.entries.values_mut() {
        v.zeroize();
    }
    let nonce = XNonce::generate();
    let mut out = header(kdf, salt, nonce.as_slice());
    let cipher = XChaCha20Poly1305::new(
        key.as_slice()
            .try_into()
            .map_err(|_| VaultError::Crypto("key size".into()))?,
    );
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plain.as_slice(),
                aad: &out,
            },
        )
        .map_err(|e| VaultError::Crypto(e.to_string()))?;
    plain.zeroize();
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Parsed header: KDF parameters, salt, nonce, and the ciphertext after it.
type Header<'a> = (KdfParams, [u8; SALT_LEN], &'a [u8], &'a [u8]);

struct Opened {
    key: Key,
    kdf: KdfParams,
    salt: [u8; SALT_LEN],
    entries: Entries,
}

fn parse_header(bytes: &[u8]) -> Result<Header<'_>, VaultError> {
    if bytes.len() < HEADER_LEN + 16 || &bytes[..8] != MAGIC {
        return Err(VaultError::Corrupt("not a vault file"));
    }
    if bytes[8] != VERSION {
        return Err(VaultError::Corrupt(
            "unsupported version, made by a newer Termex?",
        ));
    }
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().expect("4 bytes"));
    let kdf = KdfParams {
        m_kib: u32_at(9),
        t: u32_at(13),
        p: u32_at(17),
    };
    if !kdf.is_sane() {
        return Err(VaultError::Corrupt("invalid key parameters"));
    }
    let salt: [u8; SALT_LEN] = bytes[21..21 + SALT_LEN].try_into().expect("salt");
    let nonce = &bytes[21 + SALT_LEN..HEADER_LEN];
    Ok((kdf, salt, nonce, &bytes[HEADER_LEN..]))
}

fn decrypt_with(key: &Key, bytes: &[u8]) -> Result<Entries, VaultError> {
    let (_, _, nonce, ciphertext) = parse_header(bytes)?;
    let cipher = XChaCha20Poly1305::new(
        key.as_slice()
            .try_into()
            .map_err(|_| VaultError::Crypto("key size".into()))?,
    );
    let nonce = XNonce::try_from(nonce).map_err(|_| VaultError::Corrupt("nonce"))?;
    // A wrong key and a modified file look the same: authentication fails.
    let plain = Zeroizing::new(
        cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext,
                    aad: &bytes[..HEADER_LEN],
                },
            )
            .map_err(|_| VaultError::WrongPassword)?,
    );
    let contents: Contents =
        serde_json::from_slice(&plain).map_err(|_| VaultError::Corrupt("unreadable contents"))?;
    Ok(contents
        .entries
        .into_iter()
        .map(|(k, v)| (k, Zeroizing::new(v)))
        .collect())
}

fn open(bytes: &[u8], password: &str) -> Result<Opened, VaultError> {
    let (kdf, salt, _, _) = parse_header(bytes)?;
    let key = derive_key(password, &salt, kdf)?;
    let entries = decrypt_with(&key, bytes)?;
    Ok(Opened {
        key,
        kdf,
        salt,
        entries,
    })
}

struct Unlocked {
    key: Key,
    kdf: KdfParams,
    salt: [u8; SALT_LEN],
    entries: Entries,
    last_used: Instant,
}

/// The vault file and, while unlocked, its key and contents (wiped from memory on lock).
pub struct Vault {
    path: PathBuf,
    kdf: KdfParams,
    state: Mutex<Option<Unlocked>>,
}

impl Vault {
    /// A (locked) handle for the vault at `path`, which may not exist yet.
    pub fn new(path: PathBuf) -> Self {
        Self::with_params(path, KdfParams::DEFAULT)
    }

    /// Like [`new`](Self::new), with the cost used for new vaults and password changes
    /// (tests use a cheap one).
    pub fn with_params(path: PathBuf, kdf: KdfParams) -> Self {
        Self {
            path,
            kdf,
            state: Mutex::new(None),
        }
    }

    pub fn exists(&self) -> bool {
        self.path.is_file()
    }

    pub fn is_unlocked(&self) -> bool {
        self.state.lock().is_some()
    }

    /// Time since the vault was last unlocked or used; `None` when locked.
    pub fn idle(&self) -> Option<Duration> {
        self.state.lock().as_ref().map(|u| u.last_used.elapsed())
    }

    /// Create an empty vault protected by `password`, and leave it unlocked.
    pub fn create(&self, password: &str) -> Result<(), VaultError> {
        if self.exists() {
            return Err(VaultError::Exists);
        }
        let salt = <[u8; SALT_LEN]>::generate();
        let key = derive_key(password, &salt, self.kdf)?;
        let unlocked = Unlocked {
            key,
            kdf: self.kdf,
            salt,
            entries: Entries::new(),
            last_used: Instant::now(),
        };
        self.write(&unlocked)?;
        *self.state.lock() = Some(unlocked);
        Ok(())
    }

    pub fn unlock(&self, password: &str) -> Result<(), VaultError> {
        let bytes = self.read()?;
        let o = open(&bytes, password)?;
        *self.state.lock() = Some(Unlocked {
            key: o.key,
            kdf: o.kdf,
            salt: o.salt,
            entries: o.entries,
            last_used: Instant::now(),
        });
        Ok(())
    }

    /// Forget the key and contents (they're zeroed as they're dropped).
    pub fn lock(&self) {
        *self.state.lock() = None;
    }

    /// Check a password without changing the lock state.
    pub fn verify(&self, password: &str) -> Result<(), VaultError> {
        open(&self.read()?, password).map(|_| ())
    }

    /// Re-encrypt under a new master password (new salt, current default cost).
    pub fn change_password(&self, old: &str, new: &str) -> Result<(), VaultError> {
        let o = open(&self.read()?, old)?;
        let salt = <[u8; SALT_LEN]>::generate();
        let unlocked = Unlocked {
            key: derive_key(new, &salt, self.kdf)?,
            kdf: self.kdf,
            salt,
            entries: o.entries,
            last_used: Instant::now(),
        };
        self.write(&unlocked)?;
        *self.state.lock() = Some(unlocked);
        Ok(())
    }

    /// Names of the stored secrets.
    pub fn keys(&self) -> Result<Vec<String>, VaultError> {
        self.with(|u| Ok(u.entries.keys().cloned().collect()))
    }

    /// Everything in the vault (e.g. to move it back to the Keychain).
    pub fn export(&self) -> Result<Vec<(String, Zeroizing<String>)>, VaultError> {
        self.with(|u| {
            Ok(u.entries
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect())
        })
    }

    /// Delete the vault file (and its backup) and lock.
    pub fn destroy(&self) -> Result<(), VaultError> {
        self.lock();
        for path in [self.path.clone(), backup_path(&self.path)] {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn with<T>(
        &self,
        f: impl FnOnce(&mut Unlocked) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let mut state = self.state.lock();
        let u = state.as_mut().ok_or(VaultError::Locked)?;
        u.last_used = Instant::now();
        f(u)
    }

    fn read(&self) -> Result<Vec<u8>, VaultError> {
        match std::fs::read(&self.path) {
            Ok(b) => Ok(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(VaultError::Missing),
            Err(e) => Err(e.into()),
        }
    }

    fn write(&self, u: &Unlocked) -> Result<(), VaultError> {
        let bytes = seal(&u.key, u.kdf, &u.salt, &u.entries)?;
        termex_config::write_atomic(&self.path, &bytes)?;
        restrict(&self.path);
        restrict(&backup_path(&self.path));
        Ok(())
    }

    fn update(&self, f: impl FnOnce(&mut Entries)) -> Result<(), VaultError> {
        self.with(|u| {
            let before = u.entries.clone();
            f(&mut u.entries);
            if let Err(e) = self.write(u) {
                u.entries = before; // memory stays in step with the file
                return Err(e);
            }
            Ok(())
        })
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

/// Owner-only permissions (encrypted anyway, but no reason for others to read it).
fn restrict(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.exists() {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

impl SecretStore for Vault {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        Ok(self.with(|u| Ok(u.entries.get(key).map(|v| v.to_string())))?)
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        Ok(self.update(|e| {
            e.insert(key.to_owned(), Zeroizing::new(secret.to_owned()));
        })?)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        Ok(self.update(|e| {
            e.remove(key);
        })?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHEAP: KdfParams = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };

    fn vault(dir: &tempfile::TempDir) -> Vault {
        Vault::with_params(dir.path().join("vault.bin"), CHEAP)
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault(&dir);
        assert!(!v.exists());
        v.create("correct horse").unwrap();
        v.set("ssh-password:me@web:22", "hunter2").unwrap();
        v.set("ssh-passphrase:/k", "pass phrase ✓").unwrap();
        v.lock();
        assert!(v.get("ssh-password:me@web:22").is_err());

        let again = vault(&dir);
        again.unlock("correct horse").unwrap();
        assert_eq!(
            again.get("ssh-password:me@web:22").unwrap().as_deref(),
            Some("hunter2")
        );
        assert_eq!(
            again.get("ssh-passphrase:/k").unwrap().as_deref(),
            Some("pass phrase ✓")
        );
        assert_eq!(again.keys().unwrap().len(), 2);
        again.delete("ssh-passphrase:/k").unwrap();
        assert_eq!(again.get("ssh-passphrase:/k").unwrap(), None);
    }

    #[test]
    fn no_plaintext_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault(&dir);
        v.create("pw").unwrap();
        v.set("ssh-password:deploy@prod-db:22", "SuperSecret123")
            .unwrap();
        let bytes = std::fs::read(dir.path().join("vault.bin")).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("SuperSecret123"));
        assert!(!text.contains("prod-db"), "key names are encrypted too");
    }

    #[test]
    fn wrong_password() {
        let dir = tempfile::tempdir().unwrap();
        vault(&dir).create("right").unwrap();
        let v = vault(&dir);
        assert!(matches!(v.unlock("wrong"), Err(VaultError::WrongPassword)));
        assert!(!v.is_unlocked());
    }

    #[test]
    fn tampering_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.bin");
        let v = vault(&dir);
        v.create("pw").unwrap();
        v.set("k", "secret").unwrap();
        let original = std::fs::read(&path).unwrap();
        // Flip one bit anywhere: header (salt, nonce), ciphertext or tag.
        for i in [9 + 12, HEADER_LEN - 1, HEADER_LEN + 2, original.len() - 1] {
            let mut bytes = original.clone();
            bytes[i] ^= 0x01;
            std::fs::write(&path, &bytes).unwrap();
            assert!(
                vault(&dir).unlock("pw").is_err(),
                "byte {i} changed but vault opened"
            );
        }
        // Lowering the KDF cost in the header is caught too (the header is authenticated).
        let mut bytes = original.clone();
        bytes[13] = 2; // t: 1 -> 2
        std::fs::write(&path, &bytes).unwrap();
        assert!(vault(&dir).unlock("pw").is_err());
        // Garbage and truncation.
        std::fs::write(&path, b"not a vault").unwrap();
        assert!(matches!(
            vault(&dir).unlock("pw"),
            Err(VaultError::Corrupt(_))
        ));
        std::fs::write(&path, &original[..HEADER_LEN]).unwrap();
        assert!(matches!(
            vault(&dir).unlock("pw"),
            Err(VaultError::Corrupt(_))
        ));
        // Absurd cost parameters are refused before running the KDF.
        let mut bytes = original.clone();
        bytes[9..13].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            vault(&dir).unlock("pw"),
            Err(VaultError::Corrupt(_))
        ));
        // The original still opens.
        std::fs::write(&path, &original).unwrap();
        vault(&dir).unlock("pw").unwrap();
    }

    #[test]
    fn every_save_uses_a_fresh_nonce() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.bin");
        let v = vault(&dir);
        v.create("pw").unwrap();
        v.set("k", "1").unwrap();
        let a = std::fs::read(&path).unwrap();
        v.set("k", "1").unwrap();
        let b = std::fs::read(&path).unwrap();
        assert_ne!(a[21 + SALT_LEN..HEADER_LEN], b[21 + SALT_LEN..HEADER_LEN]);
        assert_eq!(
            a[21..21 + SALT_LEN],
            b[21..21 + SALT_LEN],
            "same salt, same key"
        );
    }

    #[test]
    fn change_password() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault(&dir);
        v.create("old").unwrap();
        v.set("k", "secret").unwrap();
        assert!(matches!(
            v.change_password("nope", "new"),
            Err(VaultError::WrongPassword)
        ));
        v.change_password("old", "new").unwrap();
        let again = vault(&dir);
        assert!(again.unlock("old").is_err());
        again.unlock("new").unwrap();
        assert_eq!(again.get("k").unwrap().as_deref(), Some("secret"));
    }

    #[test]
    fn create_refuses_to_overwrite_and_destroy_removes() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault(&dir);
        v.create("pw").unwrap();
        v.set("k", "v").unwrap();
        assert!(matches!(v.create("other"), Err(VaultError::Exists)));
        v.destroy().unwrap();
        assert!(!v.exists());
        assert!(!dir.path().join("vault.bin.bak").exists());
        assert!(!v.is_unlocked());
    }

    #[test]
    fn file_is_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault(&dir);
        v.create("pw").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join("vault.bin"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn idle_time() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault(&dir);
        assert_eq!(v.idle(), None);
        v.create("pw").unwrap();
        assert!(v.idle().unwrap() < Duration::from_secs(5));
    }
}
