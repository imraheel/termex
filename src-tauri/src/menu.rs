//! The commands that have keyboard shortcuts, and the macOS menu bar. Menu items emit a `menu`
//! event carrying the item id; the UI maps ids to actions (ui/src/lib/workspace/commands.ts).
//! Their accelerators are the app's keyboard shortcuts: the defaults below, changed by
//! `settings.shortcuts`. Windows has no menu bar: the UI matches the shortcuts itself.

use std::collections::BTreeMap;

use serde::Serialize;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, Submenu, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::commands::{CmdResult, CommandError};
use crate::config::AppConfig;

/// A command with a keyboard shortcut.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    /// Heading in the shortcuts settings.
    pub group: &'static str,
    /// Default shortcut on this platform.
    pub default: Option<&'static str>,
    // Both platforms' defaults, for the tests (`default` is the one in use).
    #[serde(skip)]
    #[cfg_attr(not(test), allow(dead_code))]
    mac: Option<&'static str>,
    #[serde(skip)]
    #[cfg_attr(not(test), allow(dead_code))]
    windows: Option<&'static str>,
}

/// A command with its default shortcut on macOS and on Windows/Linux. Windows terminals
/// leave Ctrl+letter to the shell (Ctrl+C, Ctrl+D, Ctrl+R…), so their app shortcuts mostly
/// use Ctrl+Shift, like Tabby's and Windows Terminal's.
const fn cmd(
    id: &'static str,
    label: &'static str,
    group: &'static str,
    mac: Option<&'static str>,
    windows: Option<&'static str>,
) -> Command {
    Command {
        id,
        label,
        group,
        default: if cfg!(target_os = "macos") {
            mac
        } else {
            windows
        },
        mac,
        windows,
    }
}

pub const COMMANDS: &[Command] = &[
    cmd(
        "quick-connect",
        "Connect via SSH…",
        "Connections",
        Some("CmdOrCtrl+O"),
        Some("Ctrl+Shift+O"),
    ),
    cmd(
        "command-palette",
        "Command Palette…",
        "Connections",
        Some("CmdOrCtrl+P"),
        Some("Ctrl+Shift+P"),
    ),
    cmd(
        "new-profile",
        "New Profile…",
        "Connections",
        Some("CmdOrCtrl+Shift+N"),
        Some("Ctrl+Shift+N"),
    ),
    cmd(
        "manage-profiles",
        "Manage Profiles…",
        "Connections",
        Some("CmdOrCtrl+Shift+P"),
        None,
    ),
    cmd(
        "import-ssh-config",
        "Import from SSH Config…",
        "Connections",
        None,
        None,
    ),
    cmd(
        "sftp",
        "Browse Files (SFTP)",
        "Connections",
        Some("CmdOrCtrl+Shift+O"),
        Some("Ctrl+Shift+E"),
    ),
    cmd(
        "reconnect",
        "Reconnect",
        "Connections",
        Some("CmdOrCtrl+R"),
        Some("Ctrl+Shift+R"),
    ),
    cmd(
        "new-tab",
        "New Tab",
        "Tabs",
        Some("CmdOrCtrl+T"),
        Some("Ctrl+Shift+T"),
    ),
    cmd(
        "close-tab",
        "Close Tab",
        "Tabs",
        Some("CmdOrCtrl+Shift+W"),
        Some("Ctrl+Shift+W"),
    ),
    cmd(
        "next-tab",
        "Select Next Tab",
        "Tabs",
        Some("CmdOrCtrl+Shift+]"),
        Some("Ctrl+Tab"),
    ),
    cmd(
        "prev-tab",
        "Select Previous Tab",
        "Tabs",
        Some("CmdOrCtrl+Shift+["),
        Some("Ctrl+Shift+Tab"),
    ),
    cmd(
        "tab-1",
        "Select Tab 1",
        "Tabs",
        Some("CmdOrCtrl+1"),
        Some("Alt+1"),
    ),
    cmd(
        "tab-2",
        "Select Tab 2",
        "Tabs",
        Some("CmdOrCtrl+2"),
        Some("Alt+2"),
    ),
    cmd(
        "tab-3",
        "Select Tab 3",
        "Tabs",
        Some("CmdOrCtrl+3"),
        Some("Alt+3"),
    ),
    cmd(
        "tab-4",
        "Select Tab 4",
        "Tabs",
        Some("CmdOrCtrl+4"),
        Some("Alt+4"),
    ),
    cmd(
        "tab-5",
        "Select Tab 5",
        "Tabs",
        Some("CmdOrCtrl+5"),
        Some("Alt+5"),
    ),
    cmd(
        "tab-6",
        "Select Tab 6",
        "Tabs",
        Some("CmdOrCtrl+6"),
        Some("Alt+6"),
    ),
    cmd(
        "tab-7",
        "Select Tab 7",
        "Tabs",
        Some("CmdOrCtrl+7"),
        Some("Alt+7"),
    ),
    cmd(
        "tab-8",
        "Select Tab 8",
        "Tabs",
        Some("CmdOrCtrl+8"),
        Some("Alt+8"),
    ),
    cmd(
        "tab-9",
        "Select Last Tab",
        "Tabs",
        Some("CmdOrCtrl+9"),
        Some("Alt+9"),
    ),
    cmd(
        "split-right",
        "Split Right",
        "Panes",
        Some("CmdOrCtrl+D"),
        Some("Ctrl+Shift+S"),
    ),
    cmd(
        "split-down",
        "Split Down",
        "Panes",
        Some("CmdOrCtrl+Shift+D"),
        Some("Ctrl+Shift+D"),
    ),
    cmd(
        "close-pane",
        "Close Pane",
        "Panes",
        Some("CmdOrCtrl+W"),
        None,
    ),
    cmd(
        "zoom-pane",
        "Zoom Pane",
        "Panes",
        Some("CmdOrCtrl+Shift+Enter"),
        Some("Ctrl+Alt+Enter"),
    ),
    cmd(
        "focus-left",
        "Select Pane Left",
        "Panes",
        Some("CmdOrCtrl+Alt+Left"),
        Some("Ctrl+Alt+Left"),
    ),
    cmd(
        "focus-right",
        "Select Pane Right",
        "Panes",
        Some("CmdOrCtrl+Alt+Right"),
        Some("Ctrl+Alt+Right"),
    ),
    cmd(
        "focus-up",
        "Select Pane Above",
        "Panes",
        Some("CmdOrCtrl+Alt+Up"),
        Some("Ctrl+Alt+Up"),
    ),
    cmd(
        "focus-down",
        "Select Pane Below",
        "Panes",
        Some("CmdOrCtrl+Alt+Down"),
        Some("Ctrl+Alt+Down"),
    ),
    cmd(
        "select-all",
        "Select All",
        "Terminal",
        Some("CmdOrCtrl+A"),
        Some("Ctrl+Shift+A"),
    ),
    // Ctrl+F belongs to the shell on Windows (e.g. moving the cursor forward).
    cmd(
        "find",
        "Find…",
        "Terminal",
        Some("CmdOrCtrl+F"),
        Some("Ctrl+Shift+F"),
    ),
    cmd(
        "clear",
        "Clear Buffer",
        "Terminal",
        Some("CmdOrCtrl+K"),
        None,
    ),
    cmd(
        "font-bigger",
        "Bigger",
        "Terminal",
        Some("CmdOrCtrl+="),
        Some("Ctrl+="),
    ),
    cmd(
        "font-smaller",
        "Smaller",
        "Terminal",
        Some("CmdOrCtrl+-"),
        Some("Ctrl+-"),
    ),
    cmd(
        "font-reset",
        "Actual Size",
        "Terminal",
        Some("CmdOrCtrl+0"),
        Some("Ctrl+0"),
    ),
    cmd(
        "settings",
        "Settings…",
        "App",
        Some("CmdOrCtrl+,"),
        Some("Ctrl+,"),
    ),
    cmd("check-updates", "Check for Updates…", "App", None, None),
    cmd("quit", "Quit Termex", "App", Some("CmdOrCtrl+Q"), None),
];

/// Shortcut of each command: its default, unless the user changed it (`""` = none).
pub fn shortcuts(overrides: &BTreeMap<String, String>) -> BTreeMap<&'static str, Option<String>> {
    COMMANDS
        .iter()
        .map(|c| {
            let accel = match overrides.get(c.id) {
                Some(a) if a.is_empty() => None,
                Some(a) => Some(a.clone()),
                None => c.default.map(str::to_owned),
            };
            (c.id, accel)
        })
        .collect()
}

/// The menu bar, with the user's shortcuts. `bare`: no shortcuts at all (while the user is
/// recording one, so the keys reach the settings page instead of running commands).
pub fn build<R: Runtime>(app: &AppHandle<R>, bare: bool) -> tauri::Result<Menu<R>> {
    let overrides = app
        .try_state::<AppConfig>()
        .map(|c| c.settings().platform_shortcuts().clone())
        .unwrap_or_default();
    let keys = shortcuts(&overrides);
    let label = |id: &str| match id {
        "about" => "About Termex",
        _ => COMMANDS
            .iter()
            .find(|c| c.id == id)
            .map_or("?", |c| c.label),
    };
    let item = |id: &str| {
        let mut b = MenuItemBuilder::with_id(id, label(id));
        if let Some(Some(accel)) = keys.get(id).filter(|_| !bare) {
            b = b.accelerator(accel);
        }
        let built = b.build(app);
        if built.is_err() {
            // A bad accelerator (e.g. hand-edited settings) must not lose the whole menu.
            tracing::warn!(id, "invalid shortcut; leaving it out");
            return MenuItemBuilder::with_id(id, label(id)).build(app);
        }
        built
    };

    let app_menu = SubmenuBuilder::new(app, "Termex")
        .item(&item("about")?)
        .item(&item("check-updates")?)
        .separator()
        .item(&item("settings")?)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        // Custom (not predefined) so the UI can confirm before quitting.
        .item(&item("quit")?)
        .build()?;

    let shell = SubmenuBuilder::new(app, "Shell")
        .item(&item("new-tab")?)
        .item(&item("quick-connect")?)
        .item(&item("new-profile")?)
        .item(&item("import-ssh-config")?)
        .item(&item("manage-profiles")?)
        .separator()
        .item(&item("reconnect")?)
        .item(&item("sftp")?)
        .separator()
        .item(&item("split-right")?)
        .item(&item("split-down")?)
        .separator()
        .item(&item("close-pane")?)
        .item(&item("close-tab")?)
        .build()?;

    let mut edit = SubmenuBuilder::new(app, "Edit");
    // Copy/paste stay predefined (the system routes them to the focused text field), except
    // while recording, when ⌘C/⌘V must be recordable too.
    if !bare {
        edit = edit.copy().paste();
    }
    let edit = edit
        .item(&item("select-all")?)
        .separator()
        .item(&item("find")?)
        .separator()
        .item(&item("clear")?)
        .build()?;

    let view = SubmenuBuilder::new(app, "View")
        .item(&item("command-palette")?)
        .separator()
        .item(&item("font-bigger")?)
        .item(&item("font-smaller")?)
        .item(&item("font-reset")?)
        .separator()
        .item(&item("zoom-pane")?)
        .separator()
        .fullscreen()
        .build()?;

    let mut window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .item(&item("next-tab")?)
        .item(&item("prev-tab")?)
        .separator()
        .item(&item("focus-left")?)
        .item(&item("focus-right")?)
        .item(&item("focus-up")?)
        .item(&item("focus-down")?)
        .separator();
    for n in 1..=9 {
        window = window.item(&item(&format!("tab-{n}"))?);
    }
    let window: Submenu<R> = window.build()?;

    MenuBuilder::new(app)
        .items(&[&app_menu, &shell, &edit, &view, &window])
        .build()
}

/// Put the menu back in step with the settings (after shortcuts change).
pub fn refresh<R: Runtime>(app: &AppHandle<R>, bare: bool) {
    if !cfg!(target_os = "macos") {
        return;
    }
    match build(app, bare) {
        Ok(menu) => {
            if let Err(e) = app.set_menu(menu) {
                tracing::warn!(error = %e, "could not replace the menu");
            }
        }
        Err(e) => tracing::warn!(error = %e, "could not build the menu"),
    }
}

pub fn forward_event<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if let Err(e) = app.emit("menu", id) {
        tracing::warn!(error = %e, id, "failed to forward menu event");
    }
}

#[derive(Serialize)]
pub struct ShortcutInfo {
    #[serde(flatten)]
    command: Command,
    /// The shortcut in effect now.
    current: Option<String>,
}

/// Every command that can have a shortcut, with its default and current one.
#[tauri::command]
pub fn shortcuts_list(config: State<'_, AppConfig>) -> Vec<ShortcutInfo> {
    let keys = shortcuts(config.settings().platform_shortcuts());
    COMMANDS
        .iter()
        .map(|c| ShortcutInfo {
            command: *c,
            current: keys.get(c.id).cloned().flatten(),
        })
        .collect()
}

/// While recording a shortcut, take every shortcut off the menu (the system would otherwise
/// run the command instead of passing the keys to the page).
#[tauri::command]
pub fn shortcuts_recording(app: AppHandle, on: bool) {
    refresh(&app, on);
}

/// Check that an accelerator is one the menu accepts.
#[tauri::command]
pub fn shortcut_validate(accelerator: String) -> CmdResult {
    accelerator
        .parse::<muda::accelerator::Accelerator>()
        .map(|_| ())
        .map_err(|e| CommandError::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_ids_are_unique_and_defaults_parse() {
        let mut ids = std::collections::HashSet::new();
        for c in COMMANDS {
            assert!(ids.insert(c.id), "duplicate id {}", c.id);
        }
        // Both platforms' defaults, whichever this test runs on.
        for platform in [|c: &Command| c.mac, |c: &Command| c.windows] {
            let mut keys = std::collections::HashSet::new();
            for d in COMMANDS.iter().filter_map(platform) {
                assert!(keys.insert(d), "{d} used twice");
                assert!(d.parse::<muda::accelerator::Accelerator>().is_ok(), "{d}");
            }
        }
    }

    #[test]
    fn windows_defaults_leave_terminal_keys_alone() {
        // Plain Ctrl+letter belongs to the shell (Ctrl+C, Ctrl+D, Ctrl+R, Ctrl+W…).
        for c in COMMANDS {
            if let Some(d) = c.windows {
                let plain_ctrl_letter = d.starts_with("Ctrl+")
                    && d.len() == "Ctrl+X".len()
                    && d.as_bytes()[5].is_ascii_alphabetic();
                assert!(!plain_ctrl_letter, "{}: {d}", c.id);
                assert!(!d.contains("CmdOrCtrl"), "{}: {d}", c.id);
            }
        }
    }

    #[test]
    fn overrides_replace_or_remove_defaults() {
        let mut o = BTreeMap::new();
        o.insert("new-tab".to_owned(), "CmdOrCtrl+Shift+T".to_owned());
        o.insert("clear".to_owned(), String::new());
        let k = shortcuts(&o);
        assert_eq!(k["new-tab"].as_deref(), Some("CmdOrCtrl+Shift+T"));
        assert_eq!(k["clear"], None);
        let split = COMMANDS.iter().find(|c| c.id == "split-right").unwrap();
        assert_eq!(k["split-right"].as_deref(), split.default);
    }
}
