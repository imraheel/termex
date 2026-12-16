//! Settings and saved-layout commands. Settings are cached in memory (sessions read the shell
//! profile from here); both are persisted under `Paths`.

use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use tauri::State;
use termex_config::{LoadedSettings, Paths, Settings, WorkspaceState};
use termex_session::SessionManager;

use crate::commands::{CmdResult, CommandError};

pub struct AppConfig {
    paths: Option<Paths>,
    settings: RwLock<Settings>,
    load_warning: Mutex<Option<String>>,
    /// Latest layout sent by the UI; re-saved with fresh directories on exit.
    state: Mutex<Option<WorkspaceState>>,
}

impl AppConfig {
    pub fn load() -> Self {
        let paths = Paths::resolve();
        let LoadedSettings { settings, warning } = match &paths {
            Some(p) => Settings::load(&p.settings()),
            None => LoadedSettings {
                settings: Settings::default(),
                warning: Some("No home directory found; settings won't be saved.".into()),
            },
        };
        if let Some(p) = &paths {
            tracing::info!(dir = %p.dir.display(), "config directory");
        }
        Self {
            paths,
            settings: RwLock::new(settings),
            load_warning: Mutex::new(warning),
            state: Mutex::new(None),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }

    /// Normalize, write `settings.toml` and keep the settings; refreshes the menu when the
    /// shortcuts changed.
    pub fn store_settings(
        &self,
        app: &tauri::AppHandle,
        settings: Settings,
    ) -> CmdResult<Settings> {
        let settings = settings.normalized();
        if let Some(paths) = &self.paths {
            settings
                .save(&paths.settings())
                .map_err(|e| CommandError::Other(e.to_string()))?;
        }
        let shortcuts_changed =
            self.settings.read().platform_shortcuts() != settings.platform_shortcuts();
        *self.settings.write() = settings.clone();
        if shortcuts_changed {
            crate::menu::refresh(app, false);
        }
        Ok(settings)
    }

    /// Imported color schemes, or none if the file is missing or unreadable.
    pub fn color_schemes(&self) -> Vec<serde_json::Value> {
        let Some(paths) = &self.paths else {
            return Vec::new();
        };
        std::fs::read(paths.color_schemes())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn store_color_schemes(&self, schemes: &[serde_json::Value]) -> CmdResult {
        let Some(paths) = &self.paths else {
            return Ok(());
        };
        let data =
            serde_json::to_vec_pretty(schemes).map_err(|e| CommandError::Other(e.to_string()))?;
        std::fs::create_dir_all(&paths.dir).map_err(|e| CommandError::Other(e.to_string()))?;
        termex_config::write_atomic(&paths.color_schemes(), &data)
            .map_err(|e| CommandError::Other(e.to_string()))
    }

    /// Final save on exit: capture where each shell currently is.
    pub fn save_state_on_exit(&self, sessions: &SessionManager) {
        let Some(paths) = &self.paths else { return };
        let Some(mut state) = self.state.lock().take() else {
            return;
        };
        state.refresh_cwds(|id| sessions.info(&id).ok().and_then(|i| i.cwd));
        match state.save(&paths.state()) {
            Ok(()) => tracing::info!(tabs = state.tabs.len(), "saved workspace state on exit"),
            Err(e) => tracing::error!(error = %e, "failed to save workspace state on exit"),
        }
    }
}

#[derive(Serialize)]
pub struct SettingsResponse {
    settings: Settings,
    /// Shown once to the user, e.g. when settings.toml had a syntax error.
    warning: Option<String>,
}

#[derive(serde::Serialize)]
pub struct AppInfo {
    version: String,
    /// This build knows where to look for updates (release builds made by scripts/release.sh).
    updates_configured: bool,
    /// Where settings, profiles and the vault live.
    config_dir: Option<String>,
}

#[tauri::command]
pub fn app_info(app: tauri::AppHandle, config: State<'_, AppConfig>) -> AppInfo {
    let updates_configured = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("endpoints"))
        .and_then(|e| e.as_array())
        .is_some_and(|e| !e.is_empty());
    AppInfo {
        version: app.package_info().version.to_string(),
        updates_configured,
        config_dir: config.paths.as_ref().map(|p| p.dir.display().to_string()),
    }
}

#[tauri::command]
pub fn settings_get(config: State<'_, AppConfig>) -> SettingsResponse {
    SettingsResponse {
        settings: config.settings(),
        warning: config.load_warning.lock().take(),
    }
}

#[tauri::command]
pub fn settings_save(
    app: tauri::AppHandle,
    config: State<'_, AppConfig>,
    settings: Settings,
) -> CmdResult<Settings> {
    let saved = config.store_settings(&app, settings)?;
    crate::sync::changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn state_load(config: State<'_, AppConfig>) -> Option<WorkspaceState> {
    WorkspaceState::load(&config.paths.as_ref()?.state())
}

#[tauri::command]
pub async fn state_save(
    config: State<'_, AppConfig>,
    sessions: State<'_, std::sync::Arc<SessionManager>>,
    mut state: WorkspaceState,
) -> CmdResult {
    let state_for_exit = state.clone();
    state.refresh_cwds(|id| sessions.info(&id).ok().and_then(|i| i.cwd));
    if let Some(paths) = &config.paths {
        state
            .save(&paths.state())
            .map_err(|e| CommandError::Other(e.to_string()))?;
    }
    // Keep the session ids so the exit save can refresh directories again.
    *config.state.lock() = Some(state_for_exit);
    Ok(())
}

// ---- imported color schemes (the UI validates and parses them; stored as given)

#[tauri::command]
pub fn color_schemes_load(config: State<'_, AppConfig>) -> Vec<serde_json::Value> {
    config.color_schemes()
}

#[tauri::command]
pub fn color_schemes_save(
    app: tauri::AppHandle,
    config: State<'_, AppConfig>,
    schemes: Vec<serde_json::Value>,
) -> CmdResult {
    config.store_color_schemes(&schemes)?;
    crate::sync::changed(&app);
    Ok(())
}

/// Largest scheme file we read (real ones are a few KB; a Windows Terminal settings.json
/// with many schemes is still well under this).
const SCHEME_FILE_MAX: u64 = 2 * 1024 * 1024;

/// The text of a color scheme file the user picked in the open dialog.
#[tauri::command]
pub fn color_scheme_read(path: std::path::PathBuf) -> CmdResult<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("itermcolors" | "json")) {
        return Err(CommandError::Other(
            "Choose an iTerm2 (.itermcolors) or Windows Terminal (.json) color scheme.".into(),
        ));
    }
    let meta = std::fs::metadata(&path).map_err(|e| CommandError::Other(e.to_string()))?;
    if meta.len() > SCHEME_FILE_MAX {
        return Err(CommandError::Other(
            "That file is too large to be a color scheme.".into(),
        ));
    }
    std::fs::read_to_string(&path).map_err(|e| CommandError::Other(e.to_string()))
}
