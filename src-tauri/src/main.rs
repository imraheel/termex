// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod config;
mod dev;
mod import;
mod menu;
mod profiles;
mod sftp;
mod ssh;
mod sync;
mod vault;

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use tauri::{Manager, RunEvent};
use termex_session::{OutputConfig, SessionManager};
use tracing_subscriber::EnvFilter;

fn main() {
    dev::mark_process_start();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("TERMEX_LOG").unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let builder = tauri::Builder::default();
    // The menu bar (and its shortcuts) is macOS only: on Windows a menu bar would sit in the
    // window, so the UI handles the shortcuts there (ui/src/lib/workspace/keys.ts).
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(|app| menu::build(app, false))
        .on_menu_event(|app, event| menu::forward_event(app, event.id().as_ref()));

    let app = builder
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(SessionManager::new(OutputConfig::default()))
        .manage(config::AppConfig::load())
        .manage(Arc::new(ssh::Prompts::default()))
        .manage(ssh::Connections::default())
        .manage(ssh::JumpPool::default())
        .manage(sftp::SftpSessions::default())
        .manage(sftp::Transfers::default())
        .manage(ssh::Secrets::load(termex_config::Paths::resolve().as_ref()))
        .manage(profiles::ProfileStore::load())
        .manage(sync::SyncService::load(
            termex_config::Paths::resolve().as_ref(),
        ))
        .setup(|app| {
            vault::start_auto_lock(app.handle().clone());
            sync::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::session_open_local,
            ssh::session_open_ssh,
            ssh::ssh_prompt_reply,
            ssh::ssh_parse_target,
            ssh::ssh_config_hosts,
            ssh::ssh_test,
            profiles::profiles_get,
            profiles::profiles_save,
            profiles::profile_target,
            profiles::profile_preview,
            profiles::profile_password,
            import::import_ssh_config_preview,
            import::import_ssh_config_apply,
            sftp::sftp_open,
            sftp::sftp_close,
            sftp::sftp_list,
            sftp::sftp_mkdir,
            sftp::sftp_rename,
            sftp::sftp_chmod,
            sftp::sftp_delete,
            sftp::sftp_resolve,
            sftp::sftp_download,
            sftp::sftp_upload,
            sftp::sftp_cancel,
            sftp::sftp_downloads_dir,
            sftp::reveal_path,
            menu::shortcuts_list,
            config::app_info,
            config::color_schemes_load,
            config::color_schemes_save,
            config::color_scheme_read,
            menu::shortcuts_recording,
            menu::shortcut_validate,
            vault::vault_status,
            vault::vault_create,
            vault::vault_unlock,
            vault::vault_unlock_remembered,
            vault::vault_lock,
            vault::vault_change_password,
            vault::vault_disable,
            vault::vault_set_remembered,
            vault::vault_entries,
            vault::vault_reveal,
            vault::vault_delete,
            sync::sync_status,
            sync::sync_open_token_page,
            sync::sync_check_token,
            sync::sync_setup,
            sync::sync_unlock,
            sync::sync_set_token,
            sync::sync_now,
            sync::sync_set_options,
            sync::sync_change_passphrase,
            sync::sync_disconnect,
            commands::session_write,
            commands::session_resize,
            commands::session_ack,
            commands::session_info,
            commands::session_close,
            commands::session_close_all,
            commands::app_quit,
            config::settings_get,
            config::settings_save,
            config::state_load,
            config::state_save,
            dev::dev_bench_config,
            dev::dev_mark,
            dev::dev_bench_report,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Termex");

    // When a quit request without an exit code (Dock → Quit, logout) last arrived; see below.
    let last_quit_request = Mutex::new(None::<Instant>);

    app.run(move |app, event| match event {
        // `app_quit` exits with a code once the UI has confirmed. A system quit request has
        // no code: let the UI ask first, unless the request is repeated quickly (UI stuck).
        RunEvent::ExitRequested {
            code: None, api, ..
        } => {
            let mut last = last_quit_request.lock();
            let repeated = last.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
            if !repeated {
                *last = Some(Instant::now());
                api.prevent_exit();
                menu::forward_event(app, "quit");
            }
        }
        RunEvent::Exit => {
            let sessions = app.state::<Arc<SessionManager>>();
            app.state::<config::AppConfig>()
                .save_state_on_exit(&sessions);
            sessions.close_all();
        }
        _ => {}
    });
}
