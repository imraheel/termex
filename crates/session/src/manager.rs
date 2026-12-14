use std::collections::HashMap;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;

use crate::{
    ExitInfo, FlowControl, OutputConfig, OutputSink, SessionBackend, SessionError, SessionId,
    SessionInfo, SpawnedSession, run_output_pump,
};

struct Entry {
    backend: Arc<dyn SessionBackend>,
    flow: Arc<FlowControl>,
}

/// Registry of live sessions. Must be used from within a Tokio runtime.
pub struct SessionManager {
    sessions: Mutex<HashMap<SessionId, Entry>>,
    config: OutputConfig,
}

impl SessionManager {
    pub fn new(config: OutputConfig) -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::new(HashMap::new()),
            config,
        })
    }

    /// Register a session and start pumping its output into `sink`.
    /// `on_exit` runs once, after all output has been delivered.
    pub fn insert(
        self: &Arc<Self>,
        spawned: SpawnedSession,
        sink: impl OutputSink,
        on_exit: impl FnOnce(ExitInfo) + Send + 'static,
    ) -> SessionId {
        let id = SessionId::new_v4();
        let flow = Arc::new(FlowControl::new(
            self.config.high_water,
            self.config.low_water,
        ));
        let SpawnedSession {
            backend,
            output,
            exit,
        } = spawned;

        self.sessions.lock().insert(
            id,
            Entry {
                backend: Arc::from(backend),
                flow: flow.clone(),
            },
        );

        let manager: Weak<Self> = Arc::downgrade(self);
        let config = self.config.clone();
        tokio::spawn(async move {
            run_output_pump(output, sink, flow, config).await;
            let info = exit.await.unwrap_or(ExitInfo {
                code: None,
                message: None,
            });
            if let Some(manager) = manager.upgrade() {
                manager.sessions.lock().remove(&id);
            }
            tracing::debug!(%id, ?info, "session ended");
            on_exit(info);
        });

        id
    }

    fn get(
        &self,
        id: &SessionId,
    ) -> Result<(Arc<dyn SessionBackend>, Arc<FlowControl>), SessionError> {
        self.sessions
            .lock()
            .get(id)
            .map(|e| (e.backend.clone(), e.flow.clone()))
            .ok_or(SessionError::NotFound)
    }

    pub fn write(&self, id: &SessionId, data: Vec<u8>) -> Result<(), SessionError> {
        self.get(id)?.0.write(data)
    }

    pub fn resize(&self, id: &SessionId, cols: u16, rows: u16) -> Result<(), SessionError> {
        self.get(id)?.0.resize(cols, rows)
    }

    pub fn info(&self, id: &SessionId) -> Result<SessionInfo, SessionError> {
        Ok(self.get(id)?.0.info())
    }

    pub fn ack(&self, id: &SessionId, bytes: usize) -> Result<(), SessionError> {
        self.get(id)?.1.ack(bytes);
        Ok(())
    }

    pub fn close(&self, id: &SessionId) -> Result<(), SessionError> {
        let entry = self
            .sessions
            .lock()
            .remove(id)
            .ok_or(SessionError::NotFound)?;
        entry.backend.close();
        // The UI won't ack anymore; let the pump drain to EOF.
        entry.flow.release();
        Ok(())
    }

    /// Close every session (e.g. the UI was reloaded and lost its handles).
    pub fn close_all(&self) -> usize {
        let entries: Vec<Entry> = self.sessions.lock().drain().map(|(_, e)| e).collect();
        for e in &entries {
            e.backend.close();
            e.flow.release();
        }
        entries.len()
    }

    pub fn len(&self) -> usize {
        self.sessions.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
