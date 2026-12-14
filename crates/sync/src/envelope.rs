//! The two gist files.
//!
//! `termex.meta.json` (plaintext) says only how to derive the key: format, Argon2id
//! parameters and salt. No connection data, no device names.
//!
//! `termex.sync.txt` holds base64 of `nonce || XChaCha20-Poly1305(bundle JSON)`, with the
//! meta's key parameters as associated data, so changing them in the gist is detected.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use termex_secrets::crypto::{self, Key};
use termex_secrets::{KdfParams, VaultError};
use zeroize::Zeroizing;

use crate::model::{BUNDLE_FORMAT, Bundle};
use crate::{Result, SyncError};

pub const META_FILE: &str = "termex.meta.json";
pub const DATA_FILE: &str = "termex.sync.txt";
pub const META_FORMAT: u32 = 1;
pub const APP: &str = "Termex";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kdf {
    pub algorithm: String,
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
    /// Base64.
    pub salt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    pub app: String,
    pub format: u32,
    pub kdf: Kdf,
}

impl Meta {
    pub fn new(salt: &[u8], params: KdfParams) -> Self {
        Self {
            app: APP.into(),
            format: META_FORMAT,
            kdf: Kdf {
                algorithm: "argon2id".into(),
                m_kib: params.m_kib,
                t: params.t,
                p: params.p,
                salt: B64.encode(salt),
            },
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let meta: Meta = serde_json::from_str(text)
            .map_err(|_| SyncError::Corrupt("unreadable termex.meta.json".into()))?;
        if meta.app != APP || meta.kdf.algorithm != "argon2id" {
            return Err(SyncError::Corrupt("not a Termex sync gist".into()));
        }
        if meta.format != META_FORMAT {
            return Err(SyncError::Corrupt(format!(
                "sync format {} is not supported; update Termex",
                meta.format
            )));
        }
        Ok(meta)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("meta serializes")
    }

    pub fn params(&self) -> KdfParams {
        KdfParams {
            m_kib: self.kdf.m_kib,
            t: self.kdf.t,
            p: self.kdf.p,
        }
    }

    pub fn salt(&self) -> Result<Vec<u8>> {
        B64.decode(&self.kdf.salt)
            .ok()
            .filter(|s| s.len() >= 8)
            .ok_or_else(|| SyncError::Corrupt("invalid salt".into()))
    }

    /// Authenticated with the bundle: format and key parameters.
    fn aad(&self) -> Vec<u8> {
        format!(
            "{APP} sync {}|argon2id|{}|{}|{}|{}",
            self.format, self.kdf.m_kib, self.kdf.t, self.kdf.p, self.kdf.salt
        )
        .into_bytes()
    }
}

/// The sync key, with the parameters it was made with.
#[derive(Serialize, Deserialize)]
struct Stored {
    meta: Meta,
    key: String,
}

#[derive(Clone)]
pub struct Crypto {
    pub meta: Meta,
    key: Key,
}

fn crypto_error(e: VaultError) -> SyncError {
    match e {
        VaultError::WrongPassword => SyncError::WrongPassphrase,
        other => SyncError::Corrupt(other.to_string()),
    }
}

impl Crypto {
    /// A new key for a new sync gist.
    pub fn create(passphrase: &str, params: KdfParams) -> Result<Self> {
        let salt = crypto::random_salt();
        let meta = Meta::new(&salt, params);
        Self::derive(passphrase, meta)
    }

    /// Derive the key for an existing gist (slow: Argon2id).
    pub fn derive(passphrase: &str, meta: Meta) -> Result<Self> {
        let key =
            crypto::derive_key(passphrase, &meta.salt()?, meta.params()).map_err(crypto_error)?;
        Ok(Self { meta, key })
    }

    /// Stored form (Keychain): the key with the parameters it belongs to.
    pub fn export(&self) -> Zeroizing<String> {
        let stored = Stored {
            meta: self.meta.clone(),
            key: B64.encode(self.key.as_slice()),
        };
        Zeroizing::new(serde_json::to_string(&stored).expect("serializes"))
    }

    /// The key from [`Crypto::export`].
    pub fn import(stored: &str) -> Result<Self> {
        let bad = || SyncError::Corrupt("stored sync key".into());
        let stored: Stored = serde_json::from_str(stored).map_err(|_| bad())?;
        let bytes = Zeroizing::new(B64.decode(&stored.key).map_err(|_| bad())?);
        if bytes.len() != 32 {
            return Err(bad());
        }
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&bytes);
        Ok(Self {
            meta: stored.meta,
            key,
        })
    }

    pub fn seal(&self, bundle: &Bundle) -> Result<String> {
        let plain = Zeroizing::new(
            serde_json::to_vec(bundle).map_err(|e| SyncError::Local(e.to_string()))?,
        );
        let sealed = crypto::seal(&self.key, &self.meta.aad(), &plain).map_err(crypto_error)?;
        Ok(B64.encode(sealed))
    }

    pub fn open(&self, data: &str) -> Result<Bundle> {
        let sealed = B64
            .decode(data.trim())
            .map_err(|_| SyncError::Corrupt("termex.sync.txt is not base64".into()))?;
        let plain = crypto::open(&self.key, &self.meta.aad(), &sealed).map_err(crypto_error)?;
        let bundle: Bundle = serde_json::from_slice(&plain)
            .map_err(|_| SyncError::Corrupt("unreadable synced data".into()))?;
        if bundle.format > BUNDLE_FORMAT {
            return Err(SyncError::Corrupt(
                "made by a newer Termex; update this one".into(),
            ));
        }
        Ok(bundle)
    }
}

#[cfg(test)]
pub(crate) const TEST_KDF: KdfParams = KdfParams {
    m_kib: 8,
    t: 1,
    p: 1,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::item;
    use serde_json::json;

    fn bundle() -> Bundle {
        Bundle {
            format: BUNDLE_FORMAT,
            saved_at: 5,
            saved_by: "Mac".into(),
            items: [(
                "profile:1".to_string(),
                item(json!({"host": "secret-host.example"}), 1, "Mac"),
            )]
            .into(),
            deleted: Default::default(),
        }
    }

    #[test]
    fn seal_open_and_nothing_in_plaintext() {
        let c = Crypto::create("passphrase", TEST_KDF).unwrap();
        let data = c.seal(&bundle()).unwrap();
        let meta_json = c.meta.to_json();
        for text in [&data, &meta_json] {
            assert!(!text.contains("secret-host"));
            assert!(
                !String::from_utf8_lossy(&B64.decode(text.trim()).unwrap_or_default())
                    .contains("secret-host")
            );
        }
        // Another device: meta from the gist + passphrase.
        let other = Crypto::derive("passphrase", Meta::parse(&meta_json).unwrap()).unwrap();
        assert_eq!(other.open(&data).unwrap().items, bundle().items);
        assert!(matches!(
            Crypto::derive("wrong", c.meta.clone()).unwrap().open(&data),
            Err(SyncError::WrongPassphrase)
        ));
        // Tampering with the key parameters in the meta is detected.
        let mut tampered = c.clone();
        tampered.meta.kdf.t = 2;
        assert!(tampered.open(&data).is_err());
    }

    #[test]
    fn stored_key_round_trip() {
        let c = Crypto::create("pw", TEST_KDF).unwrap();
        let data = c.seal(&bundle()).unwrap();
        let again = Crypto::import(&c.export()).unwrap();
        assert_eq!(again.meta, c.meta);
        assert!(again.open(&data).is_ok());
        assert!(Crypto::import("{}").is_err());
    }

    #[test]
    fn rejects_foreign_meta() {
        assert!(Meta::parse("{}").is_err());
        let mut m = Meta::new(&[0; 16], TEST_KDF);
        m.format = 99;
        assert!(Meta::parse(&serde_json::to_string(&m).unwrap()).is_err());
        m.format = 1;
        m.app = "Other".into();
        assert!(Meta::parse(&serde_json::to_string(&m).unwrap()).is_err());
    }
}
