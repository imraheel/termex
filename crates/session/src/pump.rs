use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::mpsc::{self, error::TryRecvError};
use tokio::time::Instant;

use crate::FlowControl;

/// Where batched output goes (in the app: a Tauri IPC channel). Returns `false` once the
/// receiver is gone, which stops the pump.
pub trait OutputSink: Send + 'static {
    fn send(&mut self, data: Vec<u8>) -> bool;
}

impl<F: FnMut(Vec<u8>) -> bool + Send + 'static> OutputSink for F {
    fn send(&mut self, data: Vec<u8>) -> bool {
        self(data)
    }
}

#[derive(Debug, Clone)]
pub struct OutputConfig {
    /// Minimum spacing between flushes while output is streaming.
    pub flush_interval: Duration,
    /// Flush early once a batch reaches this size.
    pub max_batch: usize,
    /// Pause when this many bytes are unacknowledged by the UI...
    pub high_water: usize,
    /// ...and resume once the UI has caught up to this level.
    pub low_water: usize,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            flush_interval: Duration::from_millis(8),
            max_batch: 64 * 1024,
            high_water: 1024 * 1024,
            low_water: 256 * 1024,
        }
    }
}

/// Moves output from a backend to a sink, batching and applying backpressure.
///
/// Latency rule: after a quiet period, the first chunk is flushed immediately (keystroke echo
/// gets no added delay). During sustained output, flushes are spaced `flush_interval` apart
/// and chunks in between are merged, capping IPC messages at ~1000/`flush_interval_ms` per second.
pub async fn run_output_pump(
    mut rx: mpsc::Receiver<Bytes>,
    mut sink: impl OutputSink,
    flow: Arc<FlowControl>,
    cfg: OutputConfig,
) {
    let mut buf: Vec<u8> = Vec::with_capacity(cfg.max_batch * 2);
    let mut last_flush: Option<Instant> = None;
    let mut closed = false;

    while !closed {
        flow.wait_for_capacity().await;

        match rx.recv().await {
            Some(chunk) => buf.extend_from_slice(&chunk),
            None => break,
        }
        closed = drain_ready(&mut rx, &mut buf, cfg.max_batch);

        if !closed && buf.len() < cfg.max_batch {
            if let Some(last) = last_flush {
                // If the previous flush was recent, keep collecting until the interval elapses.
                // If it was long ago, the deadline is already past and this flushes immediately.
                let deadline = last + cfg.flush_interval;
                while buf.len() < cfg.max_batch {
                    match tokio::time::timeout_at(deadline, rx.recv()).await {
                        Ok(Some(chunk)) => buf.extend_from_slice(&chunk),
                        Ok(None) => {
                            closed = true;
                            break;
                        }
                        Err(_) => break,
                    }
                }
            }
        }

        flow.add(buf.len());
        let out = std::mem::replace(&mut buf, Vec::with_capacity(cfg.max_batch * 2));
        if !sink.send(out) {
            break;
        }
        last_flush = Some(Instant::now());
    }
}

/// Append every chunk that is already queued. Returns `true` if the channel is closed.
fn drain_ready(rx: &mut mpsc::Receiver<Bytes>, buf: &mut Vec<u8>, max: usize) -> bool {
    while buf.len() < max {
        match rx.try_recv() {
            Ok(chunk) => buf.extend_from_slice(&chunk),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return true,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;

    fn collector() -> (Arc<Mutex<Vec<Vec<u8>>>>, impl OutputSink) {
        let out = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let out = out.clone();
            move |d: Vec<u8>| {
                out.lock().push(d);
                true
            }
        };
        (out, sink)
    }

    fn cfg() -> OutputConfig {
        OutputConfig {
            flush_interval: Duration::from_millis(8),
            max_batch: 1024,
            high_water: 4096,
            low_water: 1024,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn first_chunk_after_idle_is_flushed_immediately() {
        let (tx, rx) = mpsc::channel(16);
        let (out, sink) = collector();
        let flow = Arc::new(FlowControl::new(4096, 1024));
        tokio::spawn(run_output_pump(rx, sink, flow, cfg()));

        tx.send(Bytes::from_static(b"a")).await.unwrap();
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert_eq!(*out.lock(), vec![b"a".to_vec()]);
    }

    #[tokio::test(start_paused = true)]
    async fn bursts_are_coalesced() {
        let (tx, rx) = mpsc::channel(16);
        let (out, sink) = collector();
        let flow = Arc::new(FlowControl::new(4096, 1024));
        let pump = tokio::spawn(run_output_pump(rx, sink, flow, cfg()));

        tx.send(Bytes::from_static(b"1")).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1)).await;
        for c in [b"2", b"3", b"4"] {
            tx.send(Bytes::from_static(c)).await.unwrap();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        drop(tx);
        pump.await.unwrap();
        assert_eq!(*out.lock(), vec![b"1".to_vec(), b"234".to_vec()]);
    }

    #[tokio::test(start_paused = true)]
    async fn pauses_when_unacked_exceeds_high_water() {
        let (tx, rx) = mpsc::channel(64);
        let (out, sink) = collector();
        let flow = Arc::new(FlowControl::new(2048, 1024));
        tokio::spawn(run_output_pump(rx, sink, flow.clone(), cfg()));

        for _ in 0..8 {
            tx.send(Bytes::from(vec![0u8; 1024])).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let sent: usize = out.lock().iter().map(Vec::len).sum();
        assert!(sent <= 2048 + 1024, "sent {sent} bytes without acks");
        assert!(sent < 8 * 1024);

        flow.ack(sent);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let sent_after: usize = out.lock().iter().map(Vec::len).sum();
        assert!(sent_after > sent, "pump should resume after ack");
    }
}
