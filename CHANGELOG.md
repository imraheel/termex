# Changelog

All notable changes to Termex are documented in this file.

Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.0] - 2026-12-26

### Added

- SSH login banners are shown in the terminal, for the server and for each jump host
- Links in the terminal open in your browser with ⌘-click (Ctrl-click on Windows), and links in a server's login questions open with a click

### Changed

- Building Termex now needs Rust 1.90 or later

### Fixed

- Single sign-on logins that send a link without asking anything (keyboard-interactive with no questions, as Bifröst does) now show the link in the terminal; before, the connection seemed stuck until the server gave up

### Security

- Updated dependencies with security fixes: `zip` 9.10.1 (used by the updater on Windows; updates were already signature-checked before unpacking), `pageant` 0.2.5 (Windows SSH agent), `time` 0.3.55, and `serde_with` 3.25.0. The updater plugin is now 2.14.1, which also checks that an update's signature was made for the version it claims to be

## [0.3.2] - 2026-12-24

### Added

- A Browse… button for the private key in the profile editor; keys in your home folder are saved as `~/…`, so synced profiles work on every computer
- Find in the terminal with ⌘F (Ctrl+Shift+F on Windows): searches the focused pane and its scrollback, highlights every match, and can match case, whole words, or a regular expression. Also in the Edit menu and the pane's right-click menu

### Changed

- Dragging a tab is smooth: the tab follows the pointer and the others slide aside, in both the top and the side tab bar. The order changes once, when you drop it; Escape cancels the drag, and the side bar scrolls when you drag near its edge. A grouped tab moves within its group, and other tabs move past whole groups

## [0.3.1] - 2026-12-17

### Added

- Windows support (preview): a `-setup.exe` installer with automatic updates, the app's own window buttons, PowerShell as the local shell, saved passwords in Windows Credential Manager, the Windows OpenSSH agent or Pageant for SSH keys, Ctrl+Shift shortcuts (like Windows Terminal) so Ctrl+C, Ctrl+D and other keys reach the shell, and Ctrl+Shift+C/V (or Ctrl+C with a selection, Ctrl+V, Shift+Insert) to copy and paste
- Keyboard shortcuts are kept per platform, so syncing between a Mac and a PC keeps each one's own shortcuts

### Fixed

- In the SFTP panel, ⌘↑ now goes to the parent folder
- The close button is centered in tabs again

### Removed

- The developer HUD (View → Developer HUD) and its startup benchmark

## [0.2.1] - 2026-12-17

### Added

- SSH pane header — shows the connection (`user@host:port`) with a status dot, and buttons to reconnect and open SFTP
- Reconnect (⌘R, also in the Shell menu, pane menu, and command palette) drops the session and logs in again with a fresh connection

### Changed

- A failed SSH connection can be retried with Enter instead of only closing the pane

## [0.2.0] - 2026-12-17

### Added

- Vertical tabs — Settings → Window & Tabs → Tab bar → Left puts the tabs in a resizable list on the left
- Tab groups — tabs opened from profiles in the same profile group are kept together in a collapsible, color-coded group (a Chrome-style chip in the top bar, a header in the vertical bar), with a menu to collapse, open another profile of the group, or close the group

### Fixed

- The close button is centered in tabs

## [0.1.0] - 2026-12-15

### Added

- Initial release — local terminal with tabs, split panes, and layout restore; SSH with agent, key, password, and keyboard-interactive login, `known_hosts` checks, reconnect, and jump hosts (multi-hop, shared bastion logins); saved connections with groups, favorites, search, command palette, and import from `~/.ssh/config`; saved passwords in the macOS Keychain or an encrypted vault with auto-lock; SFTP browser with pipelined uploads and downloads, transfer queue, cancel, and Finder drag and drop; end-to-end encrypted sync of profiles, settings, color schemes and (optionally) saved passwords through a secret GitHub gist; configurable keyboard shortcuts; copy on select and paste on right click; 13 color schemes plus iTerm2 and Windows Terminal scheme import; automatic update checks

[Unreleased]: https://github.com/imraheel/termex/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/imraheel/termex/compare/v0.3.2...v0.4.0
[0.3.2]: https://github.com/imraheel/termex/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/imraheel/termex/compare/v0.2.1...v0.3.1
[0.2.1]: https://github.com/imraheel/termex/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/imraheel/termex/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/imraheel/termex/releases/tag/v0.1.0
