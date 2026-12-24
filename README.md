<p align="center">
  <img src="./src-tauri/icons/128x128@2x.png" alt="Termex app icon" width="96" height="96" />
</p>

<h1 align="center">Termex</h1>
<h3 align="center">A fast, lightweight SSH terminal for the desktop.<br />Connect, manage servers, and move files with ease.</h3>

<p align="center">
  <a href="#download">Install</a> ·
  <a href="#highlights">Highlights</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#how-to-contribute">Contribute</a> ·
  <a href="#documentation">Docs</a>
</p>

<p align="center">
  <img src="./assets/screenshot-01.png" alt="Termex main SSH terminal window with split panes" width="80%" />
</p>

<p align="center">
  <a href="https://github.com/imraheel/termex/releases"><img src="https://img.shields.io/github/v/release/imraheel/termex?style=flat-square&color=5a49f0" alt="Latest release" /></a>
  <a href="https://github.com/imraheel/termex/releases"><img src="https://img.shields.io/github/downloads/imraheel/termex/total?style=flat-square&color=5a49f0" alt="Total downloads" /></a>
  <a href="https://github.com/imraheel/termex/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/imraheel/termex/release.yml?style=flat-square&label=release%20build" alt="Release build status" /></a>
  <a href="https://github.com/imraheel/termex/stargazers"><img src="https://img.shields.io/github/stars/imraheel/termex?style=flat-square&color=5a49f0" alt="GitHub stars" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-5a49f0?style=flat-square" alt="License: GPL-3.0-only" /></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows-5a49f0?style=flat-square" alt="Platform: macOS and Windows" />
  <img src="https://img.shields.io/badge/Rust-2024-5a49f0?style=flat-square&logo=rust&logoColor=white" alt="Rust 2024 edition" />
</p>

## About

Termex is a free, open-source SSH terminal and connection manager for macOS and Windows. It brings a local terminal, SSH sessions, saved connections, and an SFTP file browser together in one native-feeling app built with Rust, Tauri, Svelte, and xterm.js.

The SSH, SFTP, and terminal engines run in Rust, so the app is a ~7 MB download that starts in under a second and stays responsive under heavy output. Connections, settings, and layouts are stored locally in plain files you can edit, and saved passwords never touch them: they live in the macOS Keychain, Windows Credential Manager, or an encrypted vault.

## Highlights

- **Connect your way:** Quick connect with `user@host`, a full `ssh …` command, or a `~/.ssh/config` alias. Log in with your SSH agent, key files, password, or two-factor prompts, with `known_hosts` checks and one-key reconnect.
- **Reach private servers:** Use jump hosts, including multi-hop chains. Tabs behind the same bastion share one login.
- **Organize connections:** Save profiles in groups, mark favorites, search, and connect from the command palette (`⌘P` on macOS, `Ctrl+Shift+P` on Windows). Import your existing hosts from `~/.ssh/config`.
- **Keep passwords safe:** Save passwords and key passphrases in the macOS Keychain or Windows Credential Manager, or in an optional encrypted vault (Argon2id + XChaCha20-Poly1305) with a master password and auto-lock.
- **Work in tabs and splits:** Split any pane; splitting an SSH pane opens another shell on the same connection, with no second login. Tabs and splits come back when you relaunch.
- **Move files with SFTP:** Browse the server, upload and download files and folders, drag and drop from Finder or File Explorer, and follow progress in a transfer queue you can cancel.
- **Sync your computers:** Keep connections and settings the same everywhere through a secret GitHub gist, end-to-end encrypted with a passphrase only you know. Saved passwords can come along too.
- **Make it yours:** Change any keyboard shortcut, pick from 13 color schemes, or import iTerm2 and Windows Terminal schemes.
- **Stay up to date:** Termex checks for new versions and installs them when you click.

## Screenshots

<table>
  <tr>
    <td width="50%">
      <img src="./assets/screenshot-02.png" alt="Termex SFTP file browser window"/>
      <p align="center"><b>SFTP.</b> Browse remote files, upload, and download over SSH.</p>
    </td>
    <td width="50%">
      <img src="./assets/screenshot-03.png" alt="Termex Settings Appearance section with color schemes, font, and cursor options"/>
      <p align="center"><b>Appearance.</b> Pick a color scheme, font, and cursor style.</p>
    </td>
  </tr>
</table>

## Supported platforms

| Platform                              | Release format |
| ------------------------------------- | -------------- |
| macOS 10.15+ (Intel)                  | `.dmg`         |
| macOS 11+ (Apple silicon)             | `.dmg`         |
| Windows 10/11 (64-bit), preview       | `-setup.exe`   |
| Linux                                 | Planned        |

## Download

Get Termex from [GitHub Releases](https://github.com/imraheel/termex/releases).

### macOS

Download `Termex_<version>_aarch64.dmg` (Apple silicon) or `Termex_<version>_x64.dmg` (Intel), open it, and drag **Termex** to **Applications**.

Termex isn't signed with an Apple Developer ID yet, so macOS blocks it the first time you open it. Allow it once:

- **macOS 15 (Sequoia) or later:** Open Termex, then go to **System Settings → Privacy & Security** and click **Open Anyway** next to *"Termex" was blocked*.
- **macOS 14 or earlier:** Right-click Termex in Applications, choose **Open**, then **Open** again.
- **Any version, from Terminal:** `xattr -dr com.apple.quarantine /Applications/Termex.app`

After that Termex opens normally, and new versions install through **Settings → About & Updates**.

### Windows

Download `Termex_<version>_x64-setup.exe` and run it. It installs for your user account, so it doesn't need administrator rights. Termex needs the Microsoft Edge WebView2 runtime: Windows 11 has it, and on Windows 10 the installer downloads it if it's missing.

Termex isn't code-signed yet, so Microsoft Defender SmartScreen may warn that it doesn't recognize the app. Click **More info**, then **Run anyway**. New versions install through **Settings → About & Updates**.

## Build from source

### Prerequisites

- macOS with the Xcode command-line tools (`xcode-select --install`), or Windows 10/11 with the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) ("Desktop development with C++") and WebView2
- [Rust](https://rustup.rs) 1.90 or later
- Node.js 20 or later with Corepack (`corepack enable`), which provides the pnpm version pinned in `package.json`

### Run

```sh
git clone https://github.com/imraheel/termex.git
cd termex
pnpm install --frozen-lockfile
pnpm dev
```

`pnpm dev` starts the app with hot reload. To create a release build, run `pnpm build`; the `.app` and `.dmg` (macOS) or the `-setup.exe` installer (Windows) are written to `target/release/bundle/`.

### Test

```sh
cargo test --workspace                                  # Rust unit and integration tests
cargo clippy --workspace --all-targets -- -D warnings   # Rust lints
pnpm check                                              # TypeScript and Svelte checks
pnpm test                                               # front-end unit tests
```

The SSH and SFTP tests run against an in-process SSH server (SFTP through the system's OpenSSH `sftp-server`), so they need no Docker or running `sshd`. They run on macOS (and Linux) only.

## Documentation

| Document | Description |
| --- | --- |
| [User Guide](./docs/guide.md) | SSH, jump hosts, profiles, vault, tabs/splits, SFTP, sync, appearance, shortcuts, and local files |
| [Install Guide](./docs/install.md) | macOS and Windows installation, Gatekeeper/SmartScreen, checksums, updates, and uninstalling |
| [Report a Bug](./docs/report-a-bug.md) | What to include, debug logs (`TERMEX_LOG=debug`), redacting secrets, and common fixes |
| [Releases & Changelog](./CHANGELOG.md) | Version history and release notes ([releasing guide](./RELEASING.md)) |
| [Security Policy](./SECURITY.md) | How to report a vulnerability privately and how Termex protects your data |
| [Contributing](./CONTRIBUTING.md) | Development setup, project layout, checks, and pull request guidelines |
| [Code of Conduct](./CODE_OF_CONDUCT.md) | Community standards and reporting |
| [ADRs](./docs/adr/README.md) | Architecture decision records |

## How to contribute

Bug reports, ideas, documentation, and code contributions are welcome. Search [existing issues](https://github.com/imraheel/termex/issues) before opening a new one, read [Report a Bug](./docs/report-a-bug.md) for logs and redaction tips, and see [CONTRIBUTING.md](./CONTRIBUTING.md) for setup, project layout, checks, and pull request guidance.

## License

Termex is licensed under the [GNU General Public License v3.0](./LICENSE) (`GPL-3.0-only`).
