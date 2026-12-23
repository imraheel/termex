# Reporting a Bug & Troubleshooting

Thank you for helping make Termex better!

> **Security issue?** Do **not** open a public issue. Follow [SECURITY.md](../SECURITY.md) to report vulnerabilities privately through GitHub's Security tab.

## Before opening an issue

1. Make sure you're running the [latest release](https://github.com/imraheel/termex/releases/latest) (**Settings → About & Updates**).
2. Search [existing issues](https://github.com/imraheel/termex/issues) to see if the problem has already been reported.

## What to include

When opening a [bug report](https://github.com/imraheel/termex/issues/new/choose), please include:

- **Termex version** (from **Settings → About & Updates**)
- **Operating system and version** (e.g., macOS 15.2 or Windows 11 24H2)
- **Hardware architecture** (on macOS: Apple silicon or Intel)
- **Steps to reproduce** the issue
- **Expected behavior** vs. **what actually happened**
- **Screenshots or error messages**, if relevant

## Capturing debug logs

Termex uses `tracing` with the `TERMEX_LOG` environment variable (default: `info`). To capture more detail while reproducing a bug, launch Termex with `TERMEX_LOG=debug`:

- **macOS:**
  ```sh
  TERMEX_LOG=debug /Applications/Termex.app/Contents/MacOS/termex
  ```
- **Windows (PowerShell):**
  ```powershell
  $env:TERMEX_LOG = "debug"
  Start-Process "$env:LOCALAPPDATA\Termex\termex.exe" -RedirectStandardOutput "$env:TEMP\termex.log"
  ```
  Termex has no console window on Windows, so this writes the log to `%TEMP%\termex.log`. Quit Termex before attaching the file.

You can also test with a clean config directory so your own profiles and settings aren't affected:

- **macOS:**
  ```sh
  TERMEX_CONFIG_DIR=/tmp/termex-test TERMEX_LOG=debug /Applications/Termex.app/Contents/MacOS/termex
  ```
- **Windows (PowerShell):**
  ```powershell
  $env:TERMEX_CONFIG_DIR = "$env:TEMP\termex-test"
  $env:TERMEX_LOG = "debug"
  Start-Process "$env:LOCALAPPDATA\Termex\termex.exe" -RedirectStandardOutput "$env:TEMP\termex.log"
  ```

### Config file locations

- **macOS:** `~/Library/Application Support/Termex/`
- **Windows:** `%APPDATA%\Termex\`

## Redact sensitive data first

Before posting logs, screenshots, or config snippets publicly, remove:

- Host names, domain names, and IP addresses
- User names and home directory paths if sensitive
- Passwords, key passphrases, and private keys
- GitHub tokens or gist IDs
- Remote directory listings or terminal output containing private data

## Common issues

- **macOS says *"Termex" was blocked*:** see [First-launch warning (Gatekeeper)](./install.md#first-launch-warning-gatekeeper).
- **Windows SmartScreen warning:** see [First-launch warning (SmartScreen)](./install.md#first-launch-warning-smartscreen).
- **SSH refuses to connect after a server rebuild:** the server's key in `~/.ssh/known_hosts` changed. Verify the new fingerprint out-of-band, then update or remove the old entry in `~/.ssh/known_hosts`.
- **Corrupted `settings.toml` or `profiles.toml`:** Termex backs up the invalid file and falls back to defaults. You can inspect or edit these files directly in your config directory.
