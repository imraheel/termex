# Termex User Guide

This guide covers everyday use of Termex: connecting over SSH, organizing servers, managing passwords, moving files with SFTP, syncing across devices, and customizing the terminal.

For installation steps, see [install.md](./install.md). To report an issue, see [report-a-bug.md](./report-a-bug.md).

## Contents

- [Quick connect and SSH](#quick-connect-and-ssh)
- [Jump hosts](#jump-hosts)
- [Saved profiles, groups, and command palette](#saved-profiles-groups-and-command-palette)
- [Passwords and the encrypted vault](#passwords-and-the-encrypted-vault)
- [Tabs, splits, and session persistence](#tabs-splits-and-session-persistence)
- [SFTP file browser](#sftp-file-browser)
- [Encrypted sync](#encrypted-sync)
- [Appearance and color schemes](#appearance-and-color-schemes)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Local files and environment variables](#local-files-and-environment-variables)
- [Updates](#updates)

---

## Quick connect and SSH

Open **Connect via SSH…** with `⌘O` (macOS) or `Ctrl+Shift+O` (Windows), or from the connections button in the tab bar. You can enter:

- `user@host` (or `user@host:port`)
- A full `ssh …` command (for example, `ssh -p 2222 -i ~/.ssh/id_ed25519 deploy@example.com`)
- A host alias from `~/.ssh/config`

### Authentication

Termex supports:

- **SSH agent** (macOS/OpenSSH agent, Windows OpenSSH agent, or Pageant)
- **Private key files** (keys inside your home folder are saved as `~/…` so synced profiles stay portable across computers)
- **Passwords**
- **Keyboard-interactive / two-factor (2FA) prompts**
- **Single sign-on logins** that send a link instead of a question: the link appears in the terminal; open it with `⌘`-click (`Ctrl`-click on Windows), log in in your browser, and the connection continues. If the server also asks a question, the link is in the dialog; click it to open it

A server's login banner (such as a legal notice) is shown in the terminal before you log in. Text from the server is shown without its control characters, so it can't change colors, move the cursor, or set the window title.

Any `http://` or `https://` link in the terminal opens in your browser with `⌘`-click (`Ctrl`-click on Windows).

### Host keys (`known_hosts`)

Termex verifies remote host keys against `~/.ssh/known_hosts`. When connecting to a host for the first time, it prompts you to trust the key. If a known host's key has changed, Termex refuses to connect to protect against spoofing.

### Reconnecting and SSH pane header

Each SSH pane shows a header with `user@host:port`, a connection status dot, and quick buttons to **Reconnect** and open **SFTP**. Press `⌘R` (macOS) or `Ctrl+Shift+R` (Windows) to drop and re-establish the SSH session. If a connection fails, press `Enter` to retry.

---

## Jump hosts

Configure a jump host (bastion) directly on a saved profile, including multi-hop chains. Tabs and splits routed through the same bastion share a single authenticated login rather than prompting you repeatedly.

---

## Saved profiles, groups, and command palette

Open **Settings → Profiles & Connections** (or `⇧⌘P` on macOS) to manage saved servers:

- **Profiles:** store host, port, username, auth method, private key path (with a **Browse…** button), jump host, color, and favorite status.
- **Groups:** organize profiles into groups. Tabs opened from profiles in the same group appear together as collapsible, color-coded tab groups when tab grouping is enabled.
- **Import from `~/.ssh/config`:** choose **Shell → Import from SSH Config…** to bring in existing hosts.
- **Command palette:** press `⌘P` (macOS) or `Ctrl+Shift+P` (Windows) to fuzzy-search profiles, groups, and favorites and connect immediately.

---

## Passwords and the encrypted vault

Termex never writes passwords or key passphrases to plain configuration files. By default, saved secrets are stored in your operating system's password store:

- **macOS:** Keychain
- **Windows:** Credential Manager

### Optional encrypted vault

You can instead enable the built-in encrypted vault under **Settings → Vault**:

- Encrypted with **Argon2id** key derivation and **XChaCha20-Poly1305** authenticated encryption (fresh 24-byte random nonce per sealed message).
- Stored locally in `vault.bin`.
- Protected by a master password, with configurable **auto-lock** after inactivity (default: `15` minutes; `0` disables auto-lock).

---

## Tabs, splits, and session persistence

- **New tab:** `⌘T` (macOS) / `Ctrl+Shift+T` (Windows)
- **Split right / down:** `⌘D` / `⇧⌘D` (macOS), `Ctrl+Shift+S` / `Ctrl+Shift+D` (Windows)
  - Splitting an SSH pane opens another shell channel over the existing SSH connection—no second login required.
  - Local tabs and splits can inherit the focused pane's working directory (`inherit_cwd`, enabled by default).
- **Tab bar position:** choose top tabs or a resizable vertical tab bar on the left under **Settings → Window & Tabs → Tab bar**.
- **Tab groups:** right-click a group chip/header to collapse, expand, open another profile from the group, or close the whole group.
- **Session restore:** open tabs and split layouts are saved to `state.json` and restored on relaunch (`restore_layout`, enabled by default).
- **Close confirmation:** when enabled (`confirm_close`), Termex asks before closing a pane, tab, or window that still has a running program or live SSH connection.

---

## SFTP file browser

In any SSH pane, open the SFTP panel from the pane header or press `⇧⌘O` (macOS) / `Ctrl+Shift+E` (Windows).

- Browse remote directories with permissions, sizes, and timestamps.
- Press `⌘↑` (macOS) to navigate to the parent folder.
- Upload and download files and folders (with pipelined transfers).
- Drag and drop files from Finder or File Explorer.
- Track active transfers and cancel them from the transfer queue.
- Pressing `⌘W` while focused inside the SFTP panel closes the SFTP panel rather than the terminal pane.

---

## Encrypted sync

Keep profiles, settings, imported color schemes, and (optionally) saved passwords synchronized across computers via a **secret GitHub gist** under **Settings → Sync**:

- Data is encrypted locally on your device using a key derived from your sync passphrase (**Argon2id + XChaCha20-Poly1305**) before upload.
- Your passphrase is never uploaded.
- Your GitHub token (needs only the `gist` scope) is kept in the system password store (Keychain / Credential Manager).
- Conflicts are handled with three-way merging.
- Local sync metadata lives in `sync.json` (contains the gist ID and keyed hashes—never plaintext values).
- Keyboard shortcuts are stored separately per platform (`shortcuts` and `shortcuts_windows`), so syncing between macOS and Windows preserves each OS's shortcuts.

---

## Appearance and color schemes

Open **Settings → Appearance** to customize:

- **13 built-in color schemes:** Termex Dark, Dracula, One Dark, Nord, Gruvbox Dark, Solarized Dark, Tokyo Night, Catppuccin Mocha, Monokai, Ayu Dark, Catppuccin Latte, Solarized Light, and GitHub Light.
- **Import custom schemes:** click **Import…** to load iTerm2 or Windows Terminal color schemes (saved to `color-schemes.json`).
- **Font & cursor:** monospace font family (defaults to `Menlo` on macOS, `Consolas` on Windows), font size (`6`–`72`, default `13`; adjust quickly with `⌘=`/`⌘-`/`⌘0` or `Ctrl+=`/`Ctrl-`/`Ctrl+0`), line height, cursor shape (`block`, `underline`, or `bar`), and blinking cursor.
- **Terminal behavior:** scrollback buffer (default `10,000` lines), visual bell or none, `copy_on_select` and `paste_on_right_click` (enabled by default on Windows), and `option_as_meta` (enabled by default on macOS).

---

## Keyboard shortcuts

Customize or clear any shortcut under **Settings → Keyboard Shortcuts**. On Windows, app shortcuts mostly use `Ctrl+Shift` so `Ctrl+C`, `Ctrl+D`, `Ctrl+R`, and other control sequences go straight to the shell.

| Action | macOS default | Windows default |
| --- | --- | --- |
| Connect via SSH… | `⌘O` | `Ctrl+Shift+O` |
| Command Palette… | `⌘P` | `Ctrl+Shift+P` |
| New Profile… | `⇧⌘N` | `Ctrl+Shift+N` |
| Manage Profiles… | `⇧⌘P` | — |
| Browse Files (SFTP) | `⇧⌘O` | `Ctrl+Shift+E` |
| Reconnect | `⌘R` | `Ctrl+Shift+R` |
| New Tab | `⌘T` | `Ctrl+Shift+T` |
| Close Tab | `⇧⌘W` | `Ctrl+Shift+W` |
| Next / Previous Tab | `⇧⌘]` / `⇧⌘[` | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Select Tab 1–8 / Last | `⌘1`–`⌘9` | `Alt+1`–`Alt+9` |
| Split Right / Down | `⌘D` / `⇧⌘D` | `Ctrl+Shift+S` / `Ctrl+Shift+D` |
| Close Pane | `⌘W` | — |
| Zoom Pane | `⇧⌘Enter` | `Ctrl+Alt+Enter` |
| Focus Pane (Left/Right/Up/Down) | `⌥⌘Arrows` | `Ctrl+Alt+Arrows` |
| Select All | `⌘A` | `Ctrl+Shift+A` |
| Find… | `⌘F` | `Ctrl+Shift+F` |
| Clear Buffer | `⌘K` | — |
| Bigger / Smaller / Reset Font | `⌘=` / `⌘-` / `⌘0` | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |
| Settings… | `⌘,` | `Ctrl+,` |
| Quit Termex | `⌘Q` | — |

### Finding text

Press `⌘F` (`Ctrl+Shift+F` on Windows) to search the focused pane, including its scrollback. All matches are highlighted and the count shows which one you're on. `Enter` jumps to the previous (older) match, `Shift+Enter` to the next one, and `Esc` closes the bar and returns to the terminal. The buttons turn on case matching, whole words, and regular expressions; Termex remembers them. Each split pane has its own search. In an SFTP panel, the same shortcut filters its files instead.

On Windows, copy and paste use `Ctrl+Shift+C` / `Ctrl+Shift+V` (or `Ctrl+C` with a selection, `Ctrl+V`, and `Shift+Insert`).

---

## Local files and environment variables

Termex stores its files in:

- **macOS:** `~/Library/Application Support/Termex/`
- **Windows:** `%APPDATA%\Termex\`

| File | Contents |
| --- | --- |
| `settings.toml` | Preferences, terminal settings, and per-platform shortcut overrides (safe to edit by hand) |
| `profiles.toml` | Saved SSH profiles and groups (no passwords; safe to edit by hand) |
| `state.json` | Open tabs and split layout for session restore |
| `color-schemes.json` | Imported custom color schemes |
| `vault.bin` | Encrypted vault (created only when the vault is enabled) |
| `sync.json` | Sync configuration and keyed hashes (no secret values) |

### Environment variables

| Variable | Effect |
| --- | --- |
| `TERMEX_CONFIG_DIR` | Override the directory used for settings, profiles, layout, and the vault |
| `TERMEX_LOG` | Control log verbosity using `tracing` env-filter syntax (default: `info`, e.g., `TERMEX_LOG=debug`) |

---

## Updates

Release builds automatically check for new versions at startup and daily while running. You can also check manually or install an available update under **Settings → About & Updates**. Updates are cryptographically signed and verified before installation.
