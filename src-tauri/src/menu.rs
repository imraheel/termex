//! Native macOS menu bar. Custom items emit a `menu` event carrying the item id; the UI maps
//! ids to actions (ui/src/lib/workspace/commands.ts). Their accelerators are the app's
//! keyboard shortcuts: the defaults below, changed by `settings.shortcuts`.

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
    pub default: Option<&'static str>,
}

const fn cmd(
    id: &'static str,
    label: &'static str,
    group: &'static str,
    default: Option<&'static str>,
) -> Command {
    Command {
        id,
        label,
        group,
        default,
    }
}

pub const COMMANDS: &[Command] = &[
    cmd(
        "quick-connect",
        "Connect via SSH…",
        "Connections",
        Some("CmdOrCtrl+O"),
    ),
    cmd(
        "command-palette",
        "Command Palette…",
        "Connections",
        Some("CmdOrCtrl+P"),
    ),
    cmd(
        "new-profile",
        "New Profile…",
        "Connections",
        Some("CmdOrCtrl+Shift+N"),
    ),
    cmd(
        "manage-profiles",
        "Manage Profiles…",
        "Connections",
        Some("CmdOrCtrl+Shift+P"),
    ),
    cmd(
        "import-ssh-config",
        "Import from SSH Config…",
        "Connections",
        None,
    ),
    cmd(
        "sftp",
        "Browse Files (SFTP)",
        "Connections",
        Some("CmdOrCtrl+Shift+O"),
    ),
    cmd("reconnect", "Reconnect", "Connections", Some("CmdOrCtrl+R")),
    cmd("new-tab", "New Tab", "Tabs", Some("CmdOrCtrl+T")),
    cmd("close-tab", "Close Tab", "Tabs", Some("CmdOrCtrl+Shift+W")),
    cmd(
        "next-tab",
        "Select Next Tab",
        "Tabs",
        Some("CmdOrCtrl+Shift+]"),
    ),
    cmd(
        "prev-tab",
        "Select Previous Tab",
        "Tabs",
        Some("CmdOrCtrl+Shift+["),
    ),
    cmd("tab-1", "Select Tab 1", "Tabs", Some("CmdOrCtrl+1")),
    cmd("tab-2", "Select Tab 2", "Tabs", Some("CmdOrCtrl+2")),
    cmd("tab-3", "Select Tab 3", "Tabs", Some("CmdOrCtrl+3")),
    cmd("tab-4", "Select Tab 4", "Tabs", Some("CmdOrCtrl+4")),
    cmd("tab-5", "Select Tab 5", "Tabs", Some("CmdOrCtrl+5")),
    cmd("tab-6", "Select Tab 6", "Tabs", Some("CmdOrCtrl+6")),
    cmd("tab-7", "Select Tab 7", "Tabs", Some("CmdOrCtrl+7")),
    cmd("tab-8", "Select Tab 8", "Tabs", Some("CmdOrCtrl+8")),
    cmd("tab-9", "Select Last Tab", "Tabs", Some("CmdOrCtrl+9")),
    cmd("split-right", "Split Right", "Panes", Some("CmdOrCtrl+D")),
    cmd(
        "split-down",
        "Split Down",
        "Panes",
        Some("CmdOrCtrl+Shift+D"),
    ),
    cmd("close-pane", "Close Pane", "Panes", Some("CmdOrCtrl+W")),
    cmd(
        "zoom-pane",
        "Zoom Pane",
        "Panes",
        Some("CmdOrCtrl+Shift+Enter"),
    ),
    cmd(
        "focus-left",
        "Select Pane Left",
        "Panes",
        Some("CmdOrCtrl+Alt+Left"),
    ),
    cmd(
        "focus-right",
        "Select Pane Right",
        "Panes",
        Some("CmdOrCtrl+Alt+Right"),
    ),
    cmd(
        "focus-up",
        "Select Pane Above",
        "Panes",
        Some("CmdOrCtrl+Alt+Up"),
    ),
    cmd(
        "focus-down",
        "Select Pane Below",
        "Panes",
        Some("CmdOrCtrl+Alt+Down"),
    ),
    cmd("select-all", "Select All", "Terminal", Some("CmdOrCtrl+A")),
    cmd("clear", "Clear Buffer", "Terminal", Some("CmdOrCtrl+K")),
    cmd("font-bigger", "Bigger", "Terminal", Some("CmdOrCtrl+=")),
    cmd("font-smaller", "Smaller", "Terminal", Some("CmdOrCtrl+-")),
    cmd("font-reset", "Actual Size", "Terminal", Some("CmdOrCtrl+0")),
    cmd("settings", "Settings…", "App", Some("CmdOrCtrl+,")),
    cmd("check-updates", "Check for Updates…", "App", None),
    cmd(
        "toggle-hud",
        "Developer HUD",
        "App",
        Some("CmdOrCtrl+Alt+H"),
    ),
    cmd("quit", "Quit Termex", "App", Some("CmdOrCtrl+Q")),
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
        .map(|c| c.settings().shortcuts)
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
        .item(&item("toggle-hud")?)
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
    let keys = shortcuts(&config.settings().shortcuts);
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
        let mut keys = std::collections::HashSet::new();
        for c in COMMANDS {
            assert!(ids.insert(c.id), "duplicate id {}", c.id);
            if let Some(d) = c.default {
                assert!(keys.insert(d), "{d} used twice");
                assert!(d.parse::<muda::accelerator::Accelerator>().is_ok(), "{d}");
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
        assert_eq!(k["split-right"].as_deref(), Some("CmdOrCtrl+D"));
    }
}
