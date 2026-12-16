use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ConfigError;
use crate::atomic::{backup_invalid, write_atomic};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// User settings, stored as `settings.toml`. Every field has a default, so partial or older
/// files load fine and unknown keys (from newer versions) are ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    pub terminal: TerminalSettings,
    pub shell: ShellSettings,
    pub behavior: BehaviorSettings,
    pub vault: VaultSettings,
    pub updates: UpdateSettings,
    /// Keyboard shortcuts on macOS changed from their defaults: command id → accelerator
    /// (`CmdOrCtrl+Shift+O`), or `""` for none.
    pub shortcuts: BTreeMap<String, String>,
    /// The same on Windows (and Linux). Kept apart because the keys differ (⌘ vs Ctrl+Shift);
    /// every device keeps both, so sync carries each platform's shortcuts unchanged.
    pub shortcuts_windows: BTreeMap<String, String>,
    pub dev: DevSettings,
}

impl Settings {
    /// This platform's shortcut changes.
    pub fn platform_shortcuts(&self) -> &BTreeMap<String, String> {
        if cfg!(target_os = "macos") {
            &self.shortcuts
        } else {
            &self.shortcuts_windows
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            terminal: TerminalSettings::default(),
            shell: ShellSettings::default(),
            behavior: BehaviorSettings::default(),
            vault: VaultSettings::default(),
            updates: UpdateSettings::default(),
            shortcuts: BTreeMap::new(),
            shortcuts_windows: BTreeMap::new(),
            dev: DevSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub scrollback: u32,
    pub color_scheme: String,
    pub copy_on_select: bool,
    /// Right-click pastes the clipboard instead of opening the context menu.
    pub paste_on_right_click: bool,
    /// Treat ⌥ as Meta (needed for Alt-shortcuts in shells/editors; disables ⌥-typed symbols).
    pub option_as_meta: bool,
    pub bell: Bell,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            font_family: if cfg!(windows) { "Consolas" } else { "Menlo" }.into(),
            font_size: 13.0,
            line_height: 1.0,
            cursor_style: CursorStyle::Block,
            cursor_blink: true,
            scrollback: 10_000,
            color_scheme: "termex-dark".into(),
            // Windows terminals copy on select and paste on right click by default.
            copy_on_select: cfg!(windows),
            paste_on_right_click: cfg!(windows),
            option_as_meta: true,
            bell: Bell::Visual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    Block,
    Underline,
    Bar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bell {
    None,
    Visual,
}

/// The local shell profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellSettings {
    /// Program to run; `None` uses `$SHELL` as a login shell (PowerShell on Windows).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BehaviorSettings {
    pub restore_layout: bool,
    /// Ask before closing a pane/tab/window while a program (not just the shell) is running.
    pub confirm_close: bool,
    /// New tabs and splits start in the focused pane's directory.
    pub inherit_cwd: bool,
    /// Where the tab bar is: across the top, or a vertical list on the left.
    pub tab_position: TabPosition,
    /// Tabs opened from profiles in the same profile group are shown as a collapsible group.
    pub group_tabs: bool,
    /// Width of the vertical tab bar, in pixels.
    pub side_tab_width: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabPosition {
    #[default]
    Top,
    Left,
}

pub const SIDE_TAB_WIDTH: std::ops::RangeInclusive<u32> = 160..=480;

impl Default for BehaviorSettings {
    fn default() -> Self {
        Self {
            restore_layout: true,
            confirm_close: true,
            inherit_cwd: true,
            tab_position: TabPosition::Top,
            group_tabs: true,
            side_tab_width: 220,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Look for a new version at startup (and daily while running).
    pub auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self { auto_check: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultSettings {
    /// Lock the vault after this many minutes without using it; 0 = never.
    pub auto_lock_minutes: u32,
}

impl Default for VaultSettings {
    fn default() -> Self {
        Self {
            auto_lock_minutes: 15,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevSettings {
    pub show_hud: bool,
}

pub struct LoadedSettings {
    pub settings: Settings,
    /// Set when the file existed but couldn't be used; defaults were loaded instead.
    pub warning: Option<String>,
}

impl Settings {
    /// Clamp values to sane ranges so a hand-edited file can't break the UI.
    pub fn normalized(mut self) -> Self {
        let t = &mut self.terminal;
        t.font_size = if t.font_size.is_finite() {
            t.font_size.clamp(6.0, 72.0)
        } else {
            13.0
        };
        t.line_height = if t.line_height.is_finite() {
            t.line_height.clamp(0.8, 3.0)
        } else {
            1.0
        };
        t.scrollback = t.scrollback.min(1_000_000);
        self.behavior.side_tab_width = self
            .behavior
            .side_tab_width
            .clamp(*SIDE_TAB_WIDTH.start(), *SIDE_TAB_WIDTH.end());
        if t.font_family.trim().is_empty() {
            t.font_family = TerminalSettings::default().font_family;
        }
        if self
            .shell
            .program
            .as_deref()
            .is_some_and(|p| p.trim().is_empty())
        {
            self.shell.program = None;
        }
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self
    }

    pub fn load(path: &Path) -> LoadedSettings {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return LoadedSettings {
                    settings: Self::default(),
                    warning: None,
                };
            }
            Err(e) => {
                return LoadedSettings {
                    settings: Self::default(),
                    warning: Some(format!(
                        "Could not read {}: {e}. Using defaults.",
                        path.display()
                    )),
                };
            }
        };
        match toml::from_str::<Settings>(&text) {
            Ok(s) => LoadedSettings {
                settings: s.normalized(),
                warning: None,
            },
            Err(e) => {
                // Keep a copy: saving later would otherwise overwrite the user's file.
                let saved = backup_invalid(path)
                    .map(|p| format!(" A copy was saved to {}.", p.display()))
                    .unwrap_or_default();
                tracing::warn!(path = %path.display(), error = %e, "invalid settings file");
                LoadedSettings {
                    settings: Self::default(),
                    warning: Some(format!(
                        "settings.toml has an error and was ignored: {}.{saved}",
                        e.message()
                    )),
                }
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let text = toml::to_string_pretty(self)?;
        write_atomic(path, text.as_bytes()).map_err(|source| ConfigError::Write {
            path: path.to_owned(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut s = Settings::default();
        s.terminal.font_size = 15.0;
        s.shell.program = Some("/bin/bash".into());
        s.shell.env.insert("FOO".into(), "bar".into());
        s.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.settings, s);
    }

    #[test]
    fn missing_file_gives_defaults_without_warning() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = Settings::load(&dir.path().join("nope.toml"));
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.settings, Settings::default());
    }

    #[test]
    fn partial_file_and_unknown_keys() {
        let s: Settings = toml::from_str(
            "[terminal]\nfont_size = 16\nfuture_option = true\n[something_new]\nx = 1\n",
        )
        .unwrap();
        assert_eq!(s.terminal.font_size, 16.0);
        assert_eq!(s.terminal.font_family, "Menlo");
        assert!(s.behavior.restore_layout);
        assert_eq!(s.behavior.tab_position, TabPosition::Top);
        assert!(s.behavior.group_tabs);
        let left: Settings = toml::from_str("[behavior]\ntab_position = \"left\"\n").unwrap();
        assert_eq!(left.behavior.tab_position, TabPosition::Left);
    }

    #[test]
    fn invalid_file_is_backed_up_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "[terminal\nfont_size = ").unwrap();
        let loaded = Settings::load(&path);
        assert!(loaded.warning.is_some());
        assert_eq!(loaded.settings, Settings::default());
        assert!(dir.path().join("settings.toml.invalid").exists());
    }

    #[test]
    fn normalizes_out_of_range_values() {
        let mut s = Settings::default();
        s.terminal.font_size = 500.0;
        s.terminal.line_height = f32::NAN;
        s.behavior.side_tab_width = 5000;
        s.shell.program = Some("  ".into());
        let s = s.normalized();
        assert_eq!(s.terminal.font_size, 72.0);
        assert_eq!(s.terminal.line_height, 1.0);
        assert_eq!(s.behavior.side_tab_width, 480);
        assert_eq!(s.shell.program, None);
    }
}
