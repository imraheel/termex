# Architecture Decision Records (ADRs)

This directory contains short records documenting significant architectural decisions made in Termex, their context, and their consequences.

## Index

| ADR | Title | Status |
| --- | --- | --- |
| [0001](./0001-rust-tauri-svelte-architecture.md) | Rust workspace with Tauri, Svelte, and xterm.js | Accepted |
| [0002](./0002-vault-and-sync-encryption.md) | Shared Argon2id + XChaCha20-Poly1305 encryption for vault and sync | Accepted |

## Adding a new ADR

1. Copy the template below into `NNNN-short-title.md` using the next sequential number.
2. Fill in **Status**, **Context**, **Decision**, and **Consequences**.
3. Add a row to the index table above.

### Template

```markdown
# NNNN. Short Title

- **Status:** Proposed | Accepted | Superseded by XXXX
- **Date:** YYYY-MM-DD

## Context

What problem or constraint prompted this decision?

## Decision

What did we choose to do?

## Consequences

What are the benefits, trade-offs, and follow-up implications?
```
