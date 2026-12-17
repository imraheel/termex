//! Startup timing: the UI reports milestones (e.g. "terminal-ready"), logged with the time
//! since the process started.

use std::sync::OnceLock;
use std::time::Instant;

static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// Call first thing in `main` so startup marks measure from process launch.
pub fn mark_process_start() {
    PROCESS_START.get_or_init(Instant::now);
}

fn since_start_ms() -> f64 {
    PROCESS_START
        .get()
        .map(|t| t.elapsed().as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// Logs a named milestone with the time since process start.
#[tauri::command]
pub fn dev_mark(name: String) {
    tracing::info!(milestone = %name, ms = format!("{:.0}", since_start_ms()), "startup mark");
}
