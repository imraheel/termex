//! Authenticated connections and how they are shared.
//!
//! - Shells in split panes share their neighbour's connection ([`ConnectionRef`]).
//! - Jump host connections are shared by every session going through them
//!   ([`ConnectionPool`]): several tabs behind the same bastion log in to it once.
//!
//! Sharing never keeps a connection alive by itself: a connection closes when the last
//! session (or the last connection tunnelled through it) drops it.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use russh::{Disconnect, client};
use tokio::sync::watch;

use crate::hostkey::ClientHandler;

pub(crate) type Handle = client::Handle<ClientHandler>;

/// An authenticated connection.
pub(crate) struct Connection {
    /// Always `Some` until dropped.
    handle: Option<Handle>,
    /// The jump host connection this one is tunnelled through; kept open while we are.
    _via: Option<Arc<Connection>>,
}

impl Connection {
    pub(crate) fn new(handle: Handle, via: Option<Arc<Connection>>) -> Self {
        Self {
            handle: Some(handle),
            _via: via,
        }
    }

    pub(crate) fn handle(&self) -> &Handle {
        self.handle.as_ref().expect("handle present until drop")
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.handle().is_closed()
    }
}

impl Drop for Connection {
    /// The last user of the connection is gone: say goodbye to the server.
    fn drop(&mut self) {
        let (Some(handle), Ok(rt)) = (self.handle.take(), tokio::runtime::Handle::try_current())
        else {
            return;
        };
        let via = self._via.take();
        rt.spawn(async move {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                handle.disconnect(Disconnect::ByApplication, "", "en"),
            )
            .await;
            // Close the tunnel only after the connection inside it.
            drop(via);
        });
    }
}

#[derive(Clone)]
pub(crate) enum ConnState {
    Connecting,
    Ready(Weak<Connection>),
    Failed,
}

impl ConnState {
    fn live(&self) -> Option<Arc<Connection>> {
        match self {
            ConnState::Ready(weak) => weak.upgrade().filter(|c| !c.is_closed()),
            _ => None,
        }
    }
}

/// Publishes a login's outcome. If dropped before [`ConnSlot::ready`] (failure, or the
/// session closed mid-login), waiters are told it failed.
pub(crate) struct ConnSlot(watch::Sender<ConnState>);

impl ConnSlot {
    pub(crate) fn new() -> (Self, watch::Receiver<ConnState>) {
        let (tx, rx) = watch::channel(ConnState::Connecting);
        (Self(tx), rx)
    }

    pub(crate) fn ready(&self, conn: &Arc<Connection>) {
        self.0.send_replace(ConnState::Ready(Arc::downgrade(conn)));
    }
}

impl Drop for ConnSlot {
    fn drop(&mut self) {
        self.0.send_if_modified(|s| {
            let failed = matches!(s, ConnState::Connecting);
            if failed {
                *s = ConnState::Failed;
            }
            failed
        });
    }
}

/// A session's connection, which another session to the same server can reuse.
#[derive(Clone)]
pub struct ConnectionRef(pub(crate) watch::Receiver<ConnState>);

impl ConnectionRef {
    /// Wait until the session has logged in. `None` if it failed, or the connection has
    /// since closed.
    pub(crate) async fn wait(&mut self) -> Option<Arc<Connection>> {
        let state = self
            .0
            .wait_for(|s| !matches!(s, ConnState::Connecting))
            .await
            .ok()?
            .clone();
        state.live()
    }
}

/// Jump host connections shared between sessions, keyed by the chain that reaches them.
#[derive(Clone, Default)]
pub struct ConnectionPool(Arc<Mutex<HashMap<String, watch::Receiver<ConnState>>>>);

impl std::fmt::Debug for ConnectionPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionPool").finish_non_exhaustive()
    }
}

impl ConnectionPool {
    /// The live connection for `key`, waiting if another session is logging in to it right
    /// now; otherwise runs `connect` and shares the result.
    pub(crate) async fn get_or_connect<F, Fut>(
        &self,
        key: &str,
        connect: F,
    ) -> Result<Arc<Connection>, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Arc<Connection>, String>>,
    {
        enum Next {
            Wait(watch::Receiver<ConnState>),
            Connect(ConnSlot),
        }
        loop {
            let next = {
                let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
                // Drop entries for connections that are gone.
                map.retain(|_, rx| {
                    let s = rx.borrow();
                    matches!(*s, ConnState::Connecting) || s.live().is_some()
                });
                match map.get(key) {
                    Some(rx) => Next::Wait(rx.clone()),
                    None => {
                        let (slot, rx) = ConnSlot::new();
                        map.insert(key.to_owned(), rx);
                        Next::Connect(slot)
                    }
                }
            };
            match next {
                Next::Connect(slot) => {
                    // On failure the slot is dropped, telling waiters to try themselves.
                    let conn = connect().await?;
                    slot.ready(&conn);
                    return Ok(conn);
                }
                Next::Wait(mut rx) => {
                    // Someone else is logging in (or has): use their connection.
                    let state = match rx.wait_for(|s| !matches!(s, ConnState::Connecting)).await {
                        Ok(s) => s.clone(),
                        Err(_) => ConnState::Failed,
                    };
                    if let Some(conn) = state.live() {
                        return Ok(conn);
                    }
                    // Their attempt failed: forget it and try ourselves.
                    let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
                    if map.get(key).is_some_and(|cur| cur.same_channel(&rx)) {
                        map.remove(key);
                    }
                }
            }
        }
    }
}
