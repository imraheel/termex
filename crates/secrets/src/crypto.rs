//! Passphrase-based encryption shared by the vault and sync: Argon2id turns a passphrase into
//! a key; XChaCha20-Poly1305 encrypts with it (random 24-byte nonce per message, so nonces
//! never repeat in practice). Associated data is authenticated but not encrypted.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::vault::{KdfParams, VaultError};

pub type Key = Zeroizing<[u8; 32]>;

pub const NONCE_LEN: usize = 24;
pub const SALT_LEN: usize = 16;
const TAG_LEN: usize = 16;

pub fn derive_key(passphrase: &str, salt: &[u8], kdf: KdfParams) -> Result<Key, VaultError> {
    if !kdf.is_sane() {
        return Err(VaultError::Corrupt("invalid key parameters"));
    }
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32))
        .map_err(|e| VaultError::Crypto(e.to_string()))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|e| VaultError::Crypto(e.to_string()))?;
    Ok(key)
}

pub fn random_salt() -> [u8; SALT_LEN] {
    <[u8; SALT_LEN]>::generate()
}

fn cipher(key: &Key) -> Result<XChaCha20Poly1305, VaultError> {
    Ok(XChaCha20Poly1305::new(
        key.as_slice()
            .try_into()
            .map_err(|_| VaultError::Crypto("key size".into()))?,
    ))
}

/// Encrypt `plain`: returns `nonce || ciphertext+tag`.
pub fn seal(key: &Key, aad: &[u8], plain: &[u8]) -> Result<Vec<u8>, VaultError> {
    let nonce = XNonce::generate();
    let ct = cipher(key)?
        .encrypt(&nonce, Payload { msg: plain, aad })
        .map_err(|e| VaultError::Crypto(e.to_string()))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(nonce.as_slice());
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Decrypt what [`seal`] made. A wrong key and tampered data both give `WrongPassword`.
pub fn open(key: &Key, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    if sealed.len() < NONCE_LEN + TAG_LEN {
        return Err(VaultError::Corrupt("too short"));
    }
    let nonce = XNonce::try_from(&sealed[..NONCE_LEN]).map_err(|_| VaultError::Corrupt("nonce"))?;
    cipher(key)?
        .decrypt(
            &nonce,
            Payload {
                msg: &sealed[NONCE_LEN..],
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| VaultError::WrongPassword)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: KdfParams = KdfParams {
        m_kib: 8,
        t: 1,
        p: 1,
    };

    #[test]
    fn round_trip_and_failures() {
        let salt = random_salt();
        let key = derive_key("correct horse", &salt, FAST).unwrap();
        let sealed = seal(&key, b"ctx", b"hello").unwrap();
        assert_eq!(open(&key, b"ctx", &sealed).unwrap().as_slice(), b"hello");
        // Fresh nonce each time.
        assert_ne!(sealed, seal(&key, b"ctx", b"hello").unwrap());

        let wrong = derive_key("wrong", &salt, FAST).unwrap();
        assert!(matches!(
            open(&wrong, b"ctx", &sealed),
            Err(VaultError::WrongPassword)
        ));
        assert!(matches!(
            open(&key, b"other", &sealed),
            Err(VaultError::WrongPassword)
        ));
        let mut bad = sealed.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(matches!(
            open(&key, b"ctx", &bad),
            Err(VaultError::WrongPassword)
        ));
        assert!(open(&key, b"ctx", &sealed[..10]).is_err());
        assert!(
            derive_key(
                "x",
                &salt,
                KdfParams {
                    m_kib: 1,
                    t: 0,
                    p: 0
                }
            )
            .is_err()
        );
    }
}
