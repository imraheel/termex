# 0002. Shared Argon2id + XChaCha20-Poly1305 Encryption for Vault and Sync

- **Status:** Accepted
- **Date:** 2026-12-15

## Context

Termex stores sensitive SSH passwords and key passphrases, and also supports syncing profiles, settings, color schemes, and optionally secrets through a secret GitHub gist. Plain configuration files must never contain secrets, and synced data must remain unreadable to GitHub or anyone who obtains the gist URL.

## Decision

1. **System password stores by default:** store saved passwords and key passphrases in macOS Keychain or Windows Credential Manager via `keyring`, and store the `gist`-scoped GitHub sync token there as well.
2. **Shared passphrase-based crypto (`crates/secrets/src/crypto.rs`):** both the optional local vault (`vault.bin`) and encrypted sync use:
   - **Argon2id (v0x13)** to derive a 32-byte key from a user passphrase and a random 16-byte salt.
   - **XChaCha20-Poly1305** authenticated encryption with a fresh random 24-byte nonce per sealed payload (`nonce || ciphertext+tag`) and authenticated associated data (AAD).
   - `zeroize` to clear derived keys and decrypted buffers from memory when dropped.
3. **Plain config isolation:** `profiles.toml`, `settings.toml`, `state.json`, and `sync.json` never contain plaintext passwords, passphrases, or tokens.
4. **Release optimization:** `argon2`, `blake2`, `chacha20`, and `poly1305` are compiled with `opt-level = 3` even in dev profiles so key derivation stays fast during development and testing.

## Consequences

- **Benefits:** one shared, well-tested cryptographic module serves both vault and sync; large 24-byte XChaCha20 nonces avoid nonce-reuse risk in practice; losing the OS keyring isn't a blocker for users who prefer a portable master-password vault.
- **Trade-offs:** losing the vault master password or sync passphrase makes the encrypted data unrecoverable by design.
