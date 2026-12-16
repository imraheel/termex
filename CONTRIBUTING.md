# Contributing to Termex

Thanks for helping improve Termex. Bug reports, feature ideas, documentation fixes, and code changes are all useful.

## Report a problem or suggest a change

Search [existing issues](https://github.com/imraheel/termex/issues) before opening a new one. For a bug, include your operating system and version (macOS or Windows), your Mac type (Intel or Apple silicon) if you use a Mac, the Termex version, steps to reproduce, what you expected, and what happened. Screenshots or error messages help; remove host names, user names, passwords, keys, and other private data before posting them.

For a larger feature or behavior change, open an issue first so the approach can be discussed before you spend time implementing it.

## Set up for development

Install the Xcode command-line tools (on Windows: the Microsoft C++ Build Tools), [Rust](https://rustup.rs) 1.87 or later, and Node.js 20 or later with Corepack enabled (`corepack enable`), which provides the pnpm version pinned in `package.json`. Then run:

```sh
git clone https://github.com/imraheel/termex.git
cd termex
pnpm install --frozen-lockfile
pnpm dev
```

The automated tests need no server: SSH and SFTP tests run against an in-process SSH server. To try connections in the app, any SSH server you can log in to works.

Useful environment variables while developing:

| Variable                  | Effect                                                                    |
| ------------------------- | ------------------------------------------------------------------------- |
| `TERMEX_CONFIG_DIR=…`   | Use another folder for settings, profiles, and the vault (keeps yours safe) |
| `TERMEX_LOG=debug`      | More logging (`tracing` env-filter syntax)                                |
| `TERMEX_AUTOBENCH=exit` | Run the 100 MB output benchmark at startup, print the result, and quit    |

## Project layout

| Path                                   | Purpose                                                                  |
| -------------------------------------- | ------------------------------------------------------------------------ |
| [`crates/session/`](./crates/session/) | Transport-agnostic sessions: output batching, backpressure, registry     |
| [`crates/pty/`](./crates/pty/)         | Local shell sessions, process directory and name lookup                  |
| [`crates/ssh/`](./crates/ssh/)         | SSH (russh): targets and `~/.ssh/config`, `known_hosts`, auth, jump hosts, SFTP, import |
| [`crates/secrets/`](./crates/secrets/) | Saved passwords and passphrases: macOS Keychain, Windows Credential Manager, and the encrypted vault |
| [`crates/config/`](./crates/config/)   | App paths, settings, profiles, and saved layout (atomic writes)          |
| [`crates/sync/`](./crates/sync/)       | Encrypted sync: item model, three-way merge, gist format, GitHub backend |
| [`src-tauri/`](./src-tauri/)           | Tauri app: IPC commands, native menu, transfers, updater; little logic   |
| [`ui/`](./ui/)                         | Svelte interface: workspace, terminal panes, settings, SFTP panel        |
| [`scripts/`](./scripts/)               | Release and version tools                                                |

Your data lives in `~/Library/Application Support/Termex/`: `settings.toml` and `profiles.toml` (safe to edit by hand), `state.json` (open tabs), `vault.bin` when the vault is on, and `sync.json` when sync is on (gist id and keyed hashes of what was last synced, no values). Passwords are never written to these files.

Terminal output flows from the PTY or SSH channel through a bounded queue and an output pump (flushing at most every 8 ms or 64 KB) to a raw-byte Tauri channel and `xterm.write`. The UI acknowledges rendered bytes; with more than 1 MB unacknowledged, the pump pauses until it drops below 256 KB, which in turn slows the program producing the output.

## Check your work

Run these commands before opening a pull request:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm check
pnpm test
pnpm build
```

Add or update tests when behavior changes. Keep documentation and screenshots in sync with changes people will see, and add a line under **Unreleased** in [CHANGELOG.md](./CHANGELOG.md).

## Open a pull request

Keep the pull request focused. Explain what changed and why, link the relevant issue when there is one, and list the checks you ran. Include before-and-after screenshots for interface changes.

Contributions to this repository are provided under its [GPL-3.0-only license](./LICENSE). If you include third-party code or assets, identify their source and license in the pull request.
