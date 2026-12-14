//! Phase 0 measurement hooks. `TERMEX_AUTOBENCH=1` makes the UI run the throughput
//! benchmark on startup and report here; `TERMEX_AUTOBENCH=exit` also quits afterwards.

use std::sync::OnceLock;
use std::time::Instant;

use serde::Serialize;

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

/// Logs a named milestone (e.g. "terminal-ready") with time since process start.
#[tauri::command]
pub fn dev_mark(name: String) {
    tracing::info!(milestone = %name, ms = format!("{:.0}", since_start_ms()), "startup mark");
    if std::env::var("TERMEX_AUTOBENCH").is_ok() {
        println!("MARK {name} {:.0}ms", since_start_ms());
    }
}

#[derive(Serialize)]
pub struct BenchConfig {
    autorun: bool,
}

#[tauri::command]
pub fn dev_bench_config() -> BenchConfig {
    BenchConfig {
        autorun: std::env::var("TERMEX_AUTOBENCH").is_ok(),
    }
}

#[tauri::command]
pub fn dev_bench_report(app: tauri::AppHandle, report: serde_json::Value) {
    println!("BENCH_REPORT {report}");
    if std::env::var("TERMEX_AUTOBENCH").as_deref() == Ok("exit") {
        app.exit(0);
    }
}
