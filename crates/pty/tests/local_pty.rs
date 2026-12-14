use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use termex_pty::{PtyOptions, spawn_local};
use termex_session::{OutputConfig, SessionManager};
use tokio::sync::oneshot;

fn sh(script: &str) -> PtyOptions {
    PtyOptions {
        program: Some("/bin/sh".into()),
        args: Some(vec!["-c".into(), script.into()]),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_command_and_reports_exit_code() {
    let manager = SessionManager::new(OutputConfig::default());
    let out = Arc::new(Mutex::new(Vec::new()));
    let (done_tx, done_rx) = oneshot::channel();

    let spawned = spawn_local(sh("printf 'hello from pty'; exit 3")).unwrap();
    let sink_out = out.clone();
    manager.insert(
        spawned,
        move |d: Vec<u8>| {
            sink_out.lock().extend(d);
            true
        },
        move |exit| {
            let _ = done_tx.send(exit);
        },
    );

    let exit = tokio::time::timeout(Duration::from_secs(10), done_rx)
        .await
        .expect("session should exit")
        .unwrap();
    assert_eq!(exit.code, Some(3));
    assert!(String::from_utf8_lossy(&out.lock()).contains("hello from pty"));
    assert!(manager.is_empty(), "exited session should be removed");
}

#[tokio::test(flavor = "multi_thread")]
async fn input_reaches_the_child() {
    let manager = SessionManager::new(OutputConfig::default());
    let out = Arc::new(Mutex::new(Vec::new()));
    let (done_tx, done_rx) = oneshot::channel();

    let spawned = spawn_local(sh("read line; echo \"got:$line\"")).unwrap();
    let sink_out = out.clone();
    let id = manager.insert(
        spawned,
        move |d: Vec<u8>| {
            sink_out.lock().extend(d);
            true
        },
        move |exit| {
            let _ = done_tx.send(exit);
        },
    );
    manager.write(&id, b"ping\n".to_vec()).unwrap();

    tokio::time::timeout(Duration::from_secs(10), done_rx)
        .await
        .expect("session should exit")
        .unwrap();
    assert!(String::from_utf8_lossy(&out.lock()).contains("got:ping"));
}

#[tokio::test(flavor = "multi_thread")]
async fn close_kills_the_child() {
    let manager = SessionManager::new(OutputConfig::default());
    let (done_tx, done_rx) = oneshot::channel();
    let spawned = spawn_local(sh("sleep 60")).unwrap();
    let id = manager.insert(
        spawned,
        |_d: Vec<u8>| true,
        move |exit| {
            let _ = done_tx.send(exit);
        },
    );
    manager.close(&id).unwrap();
    tokio::time::timeout(Duration::from_secs(10), done_rx)
        .await
        .expect("closed session should end")
        .unwrap();
}

/// Backend-only throughput: PTY -> pump -> sink that acks immediately.
/// Run with: cargo test -p termex-pty --release -- --ignored --nocapture
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn throughput_100mb() {
    const BYTES: usize = 100 * 1024 * 1024;
    let manager = SessionManager::new(OutputConfig::default());
    let total = Arc::new(AtomicUsize::new(0));
    let messages = Arc::new(AtomicUsize::new(0));
    let (done_tx, done_rx) = oneshot::channel();

    let script = format!("yes \"$(printf '%079d' 0)\" | head -c {BYTES}");
    let spawned = spawn_local(sh(&script)).unwrap();
    let id_cell: Arc<Mutex<Option<termex_session::SessionId>>> = Arc::default();

    let start = Instant::now();
    let (t, m, mgr, idc) = (
        total.clone(),
        messages.clone(),
        manager.clone(),
        id_cell.clone(),
    );
    let id = manager.insert(
        spawned,
        move |d: Vec<u8>| {
            t.fetch_add(d.len(), Ordering::Relaxed);
            m.fetch_add(1, Ordering::Relaxed);
            if let Some(id) = *idc.lock() {
                let _ = mgr.ack(&id, d.len());
            }
            true
        },
        move |_| {
            let _ = done_tx.send(());
        },
    );
    *id_cell.lock() = Some(id);
    // Bytes sent before the id was known were never acked; settle that debt now.
    let _ = manager.ack(&id, usize::MAX);

    tokio::time::timeout(Duration::from_secs(120), done_rx)
        .await
        .expect("benchmark timed out")
        .unwrap();
    let secs = start.elapsed().as_secs_f64();
    let bytes = total.load(Ordering::Relaxed);
    let msgs = messages.load(Ordering::Relaxed);
    println!(
        "backend throughput: {:.1} MB in {:.2}s = {:.0} MB/s, {} messages (avg {:.0} KB)",
        bytes as f64 / 1e6,
        secs,
        bytes as f64 / 1e6 / secs,
        msgs,
        bytes as f64 / msgs as f64 / 1024.0
    );
    assert!(bytes >= BYTES, "received {bytes} bytes");
}

#[tokio::test(flavor = "multi_thread")]
async fn info_reports_cwd_and_foreground_program() {
    let manager = SessionManager::new(OutputConfig::default());
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let spawned = spawn_local(PtyOptions {
        program: Some("/bin/sh".into()),
        // Interactive, so commands run as their own foreground process group.
        args: Some(vec!["-i".into()]),
        cwd: Some(dir.clone()),
        ..Default::default()
    })
    .unwrap();
    let id = manager.insert(spawned, |_d: Vec<u8>| true, |_| {});

    let info = manager.info(&id).unwrap();
    assert_eq!(
        std::fs::canonicalize(info.cwd.expect("cwd")).unwrap(),
        dir,
        "shell starts in the requested directory"
    );
    assert!(info.shell.is_some());
    assert_eq!(
        info.foreground, None,
        "idle shell has no foreground program"
    );

    manager.write(&id, b"sleep 5\n".to_vec()).unwrap();
    let mut fg = None;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        fg = manager.info(&id).unwrap().foreground;
        if fg.is_some() {
            break;
        }
    }
    assert_eq!(fg.as_deref(), Some("sleep"));
    manager.close(&id).unwrap();
}
