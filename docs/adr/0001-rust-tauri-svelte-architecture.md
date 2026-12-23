# 0001. Rust Workspace with Tauri, Svelte, and xterm.js

- **Status:** Accepted
- **Date:** 2026-12-15

## Context

Termex needs to be a small, fast desktop SSH terminal for macOS and Windows with local PTY sessions, SSH/SFTP, jump hosts, secure secret storage, and encrypted sync—without bundling a full Chromium browser or sacrificing terminal throughput under heavy output.

## Decision

Build Termex as a Rust workspace wrapped in a thin Tauri 2 shell, with a Svelte 5 + xterm.js 6 user interface:

- **Core crates (`crates/`):**
  - `session`: transport-agnostic session management, bounded output batching, and backpressure.
  - `pty`: local shell PTY sessions and foreground process / directory lookup.
  - `ssh`: SSH and SFTP built on `russh` (using `ring` instead of `aws-lc-rs` to keep the binary ~4 MB smaller), `known_hosts` checks, auth, jump hosts, and `~/.ssh/config` import.
  - `secrets`: OS password stores (`keyring` with `apple-native` / `windows-native`) and the encrypted vault.
  - `config`: atomic file persistence for `settings.toml`, `profiles.toml`, `state.json`, `color-schemes.json`, and `sync.json`.
  - `sync`: item model, three-way merge, encrypted envelope, and GitHub gist backend.
- **App shell (`src-tauri/`):** thin IPC bridge, native macOS menu, transfers, and signed updater.
- **UI (`ui/`):** Svelte 5 interface rendering terminals via xterm.js (with WebGL, fit, and unicode11 addons).
- **Backpressure:** terminal output flushes from a bounded queue at most every 8 ms or 64 KB over a raw-byte Tauri channel to `xterm.write`. The UI acknowledges rendered bytes; when more than 1 MB is unacknowledged, the pump pauses until it drops below 256 KB.

## Consequences

- **Benefits:** small download size (~7 MB), fast startup (under a second), responsive UI under heavy output, and clear separation between testable Rust logic and UI code.
- **Trade-offs:** relies on the platform WebView (WKWebView on macOS, WebView2 on Windows 10/11), so minor platform rendering differences must be accounted for, and Windows 10 users need WebView2 installed by the setup executable if missing.
