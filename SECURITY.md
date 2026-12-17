# Security Policy

Termex holds SSH connections, saved passwords, and keys to your servers, so security reports are taken seriously. Thank you for helping keep Termex and its users safe.

## Supported versions

Security fixes go into the latest release only. Termex updates itself (**Settings → About & Updates**), so please check that a problem still happens on the [latest release](https://github.com/imraheel/termex/releases/latest) before reporting it.

| Version         | Supported |
| --------------- | --------- |
| Latest release  | Yes       |
| Older releases  | No        |

## Reporting a vulnerability

**Please don't open a public issue, discussion, or pull request for a security problem.**

Report it privately through GitHub instead:

1. Go to the [Security tab](https://github.com/imraheel/termex/security) of this repository.
2. Click **Report a vulnerability**.
3. Describe the problem and submit. Only the maintainers can see the report.

Please include:

- What the problem is and what an attacker could do with it
- Steps to reproduce, or a proof of concept
- The Termex version and your operating system (macOS or Windows, and its version)
- Any logs or screenshots that help, with host names, user names, passwords, and keys removed

You'll get a reply within a few days. Once the problem is confirmed, a fix is released as soon as practical, and you'll be credited in the release notes unless you'd rather not be. Please give us a chance to release the fix before you share details publicly.

## Scope

Reports are especially welcome about:

- **Saved secrets:** passwords and key passphrases leaking out of the macOS Keychain, Windows Credential Manager, or the encrypted vault, or ending up in plain files or logs
- **The vault:** weaknesses in its encryption (Argon2id + XChaCha20-Poly1305), auto-lock, or "unlock automatically"
- **Sync:** anything that lets the GitHub gist, GitHub itself, or someone with the gist's link read or change your data without the sync passphrase
- **SSH:** host key checks that can be skipped or fooled, or authentication that falls back to something weaker than expected
- **SFTP:** writing files outside the folder you chose, such as through crafted remote file names
- **Updates:** installing an update whose signature doesn't verify
- **The app itself:** a remote server, terminal output, or an imported file (`~/.ssh/config`, color schemes) running code or reaching the app's internal commands

These are known and out of scope:

- The installers aren't code-signed yet (ad-hoc on macOS, unsigned on Windows), so macOS Gatekeeper and Windows SmartScreen warn on first launch. Updates are still signed and verified.
- Someone who can already use your unlocked computer as you (they can read your Keychain or Credential Manager the same way Termex does)
- Problems in a dependency that don't affect Termex. Please report those to the dependency's project.

## How Termex protects your data

- **Saved passwords and key passphrases** are kept in the macOS Keychain or Windows Credential Manager, or in an optional vault file encrypted with a master password. They never go into the profiles, settings, layout, or sync state files.
- **Sync** encrypts everything on your computer, with a key derived from a passphrase only you know, before it reaches the secret GitHub gist. The passphrase is never uploaded, and the GitHub token (scope `gist` only) stays in the system password store.
- **SSH host keys** are checked against `~/.ssh/known_hosts`. You're asked before connecting to an unknown host, and Termex refuses to connect when a known host's key has changed.
- **Updates** are signed, and the app checks the signature before installing anything.
