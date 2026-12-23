# Installing Termex

Download the latest release from [GitHub Releases](https://github.com/imraheel/termex/releases).

## Supported platforms

| Platform | Release file | Status |
| --- | --- | --- |
| macOS 11+ (Apple silicon) | `Termex_<version>_aarch64.dmg` | Supported |
| macOS 10.15+ (Intel) | `Termex_<version>_x64.dmg` | Supported |
| Windows 10/11 (64-bit) | `Termex_<version>_x64-setup.exe` | Preview |
| Linux | — | Planned |

---

## macOS

1. Download the `.dmg` matching your Mac:
   - `Termex_<version>_aarch64.dmg` for Apple silicon (M1 or later)
   - `Termex_<version>_x64.dmg` for Intel Macs
2. Open the `.dmg` and drag **Termex** into **Applications**.

### First-launch warning (Gatekeeper)

Termex isn't signed with an Apple Developer ID yet (it is ad-hoc signed), so macOS blocks it the first time you open it. You only need to allow it once:

- **macOS 15 (Sequoia) or later:** Open Termex, then go to **System Settings → Privacy & Security** and click **Open Anyway** next to *"Termex" was blocked*.
- **macOS 14 (Sonoma) or earlier:** Right-click **Termex** in **Applications**, choose **Open**, then click **Open** again.
- **Any macOS version via Terminal:**
  ```sh
  xattr -dr com.apple.quarantine /Applications/Termex.app
  ```

After that, Termex opens normally.

---

## Windows

1. Download `Termex_<version>_x64-setup.exe`.
2. Run the installer. It installs for your user account and does **not** require administrator privileges.

### WebView2 runtime

Termex uses the Microsoft Edge WebView2 runtime:

- **Windows 11:** already included.
- **Windows 10:** the installer downloads WebView2 automatically if it is missing.

### First-launch warning (SmartScreen)

Termex isn't code-signed yet, so Microsoft Defender SmartScreen may show *"Windows protected your PC"*. Click **More info**, then click **Run anyway**.

---

## Verifying downloads

Each GitHub release includes a `SHA256SUMS` file so you can verify your download hasn't been corrupted or tampered with:

- **macOS / Linux:**
  ```sh
  shasum -a 256 -c SHA256SUMS --ignore-missing
  ```
- **Windows (PowerShell):**
  ```powershell
  Get-FileHash .\Termex_<version>_x64-setup.exe -Algorithm SHA256
  ```
  Compare the output hash with the corresponding line in `SHA256SUMS`.

---

## Updating

Release builds check for updates automatically at startup and daily while running. To check or install manually, open **Settings → About & Updates** (or choose **Termex → Check for Updates…** on macOS).

All auto-updates are signed and verified by Termex before installing.

---

## Uninstalling

### macOS

1. Quit Termex.
2. Move `/Applications/Termex.app` to the Trash.
3. *(Optional)* Remove local settings, profiles, and vault data:
   ```sh
   rm -rf ~/Library/Application\ Support/Termex
   ```
   Saved passwords stored in macOS Keychain can be removed from **Keychain Access**.

### Windows

1. Quit Termex.
2. Uninstall **Termex** from **Settings → Apps → Installed apps**.
3. *(Optional)* Remove local settings, profiles, and vault data by deleting `%APPDATA%\Termex\`.
   Saved passwords stored in Windows Credential Manager can be removed from **Control Panel → Credential Manager**.

---

## Building from source

See the **Build from source** section in [README.md](../README.md#build-from-source) or [CONTRIBUTING.md](../CONTRIBUTING.md#set-up-for-development) for prerequisites, running with hot reload, and running tests.
