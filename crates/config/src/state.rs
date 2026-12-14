use std::path::Path;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ConfigError;
use crate::atomic::write_atomic;

pub const STATE_VERSION: u32 = 1;

/// Open tabs and their split layouts, saved as `state.json` so they can be restored on the
/// next launch. Contains no secrets and no terminal contents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceState {
    pub version: u32,
    pub active_tab: usize,
    pub tabs: Vec<TabState>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            active_tab: 0,
            tabs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Index of the focused pane, in depth-first pane order.
    pub focused_index: usize,
    pub layout: LayoutNode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDir {
    /// Side by side.
    Row,
    /// Stacked.
    Column,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LayoutNode {
    Split {
        dir: SplitDir,
        ratio: f32,
        a: Box<LayoutNode>,
        b: Box<LayoutNode>,
    },
    Pane {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        /// Remote pane: where it was connected. Restored panes reconnect on request.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshPaneTarget>,
        /// Saved profile the remote pane was opened from (its settings win on reconnect).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        /// Live session in this pane, sent by the UI so the backend can look up its current
        /// directory when saving. Never written to disk.
        #[serde(default, skip_serializing)]
        session_id: Option<Uuid>,
    },
}

/// An SSH destination as the user entered it (no secrets).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SshPaneTarget {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    /// Other connection options (jump hosts, auth method, …), kept as they are.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl Default for LayoutNode {
    fn default() -> Self {
        LayoutNode::Pane {
            cwd: None,
            ssh: None,
            profile: None,
            session_id: None,
        }
    }
}

impl LayoutNode {
    pub fn for_each_pane_mut(&mut self, f: &mut impl FnMut(&mut Option<String>, Option<Uuid>)) {
        match self {
            LayoutNode::Split { a, b, .. } => {
                a.for_each_pane_mut(f);
                b.for_each_pane_mut(f);
            }
            // Remote panes have no local directory to track.
            LayoutNode::Pane { ssh: Some(_), .. } => {}
            LayoutNode::Pane {
                cwd, session_id, ..
            } => f(cwd, *session_id),
        }
    }

    fn sanitize(&mut self) {
        if let LayoutNode::Split { ratio, a, b, .. } = self {
            *ratio = if ratio.is_finite() {
                ratio.clamp(0.05, 0.95)
            } else {
                0.5
            };
            a.sanitize();
            b.sanitize();
        }
    }
}

impl WorkspaceState {
    /// Fill in each pane's directory using `lookup(session_id)`. Panes whose session is gone
    /// keep their previous directory.
    pub fn refresh_cwds(&mut self, mut lookup: impl FnMut(Uuid) -> Option<String>) {
        for tab in &mut self.tabs {
            tab.layout.for_each_pane_mut(&mut |cwd, session| {
                if let Some(fresh) = session.and_then(&mut lookup) {
                    *cwd = Some(fresh);
                }
            });
        }
    }

    pub fn sanitized(mut self) -> Self {
        self.version = STATE_VERSION;
        for tab in &mut self.tabs {
            tab.layout.sanitize();
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = 0;
        }
        self
    }

    /// Returns `None` if there is no saved state or it can't be read (logged, not fatal).
    pub fn load(path: &Path) -> Option<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "could not read state");
                return None;
            }
        };
        match serde_json::from_str::<WorkspaceState>(&text) {
            Ok(s) => Some(s.sanitized()),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "ignoring invalid state file");
                None
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let text = serde_json::to_vec_pretty(self)?;
        write_atomic(path, &text).map_err(|source| ConfigError::Write {
            path: path.to_owned(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(session: Uuid) -> WorkspaceState {
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "active_tab": 0,
            "tabs": [{
                "custom_title": "work",
                "focused_index": 1,
                "layout": {
                    "kind": "split", "dir": "row", "ratio": 0.4,
                    "a": { "kind": "pane", "cwd": "/tmp" },
                    "b": { "kind": "pane", "session_id": session.to_string() }
                }
            }]
        }))
        .unwrap()
    }

    #[test]
    fn session_ids_are_not_persisted() {
        let s = sample(Uuid::new_v4());
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("session_id"));
    }

    #[test]
    fn refresh_cwds_uses_live_sessions_only() {
        let live = Uuid::new_v4();
        let mut s = sample(live);
        s.refresh_cwds(|id| (id == live).then(|| "/Users/me/project".to_string()));
        let LayoutNode::Split { a, b, .. } = &s.tabs[0].layout else {
            panic!()
        };
        assert_eq!(
            **a,
            LayoutNode::Pane {
                cwd: Some("/tmp".into()),
                ssh: None,
                profile: None,
                session_id: None
            }
        );
        let LayoutNode::Pane { cwd, .. } = &**b else {
            panic!()
        };
        assert_eq!(cwd.as_deref(), Some("/Users/me/project"));
    }

    #[test]
    fn roundtrip_and_sanitize() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let mut s = sample(Uuid::new_v4());
        s.active_tab = 7;
        if let LayoutNode::Split { ratio, .. } = &mut s.tabs[0].layout {
            *ratio = 3.0;
        }
        s.save(&path).unwrap();
        let loaded = WorkspaceState::load(&path).unwrap();
        assert_eq!(loaded.active_tab, 0);
        let LayoutNode::Split { ratio, .. } = loaded.tabs[0].layout else {
            panic!()
        };
        assert_eq!(ratio, 0.95);
    }

    #[test]
    fn ssh_panes_roundtrip_and_skip_cwd_refresh() {
        let live = Uuid::new_v4();
        let mut s: WorkspaceState = serde_json::from_value(serde_json::json!({
            "tabs": [{ "layout": {
                "kind": "pane",
                "ssh": { "host": "web", "user": "deploy", "port": 2222, "jump": [{ "host": "b" }] },
                "profile": "p1",
                "session_id": live.to_string()
            }}]
        }))
        .unwrap();
        s.refresh_cwds(|_| Some("/somewhere/local".into()));
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(
            json["tabs"][0]["layout"],
            serde_json::json!({
                "kind": "pane",
                "ssh": { "host": "web", "user": "deploy", "port": 2222, "jump": [{ "host": "b" }] },
                "profile": "p1"
            })
        );
    }

    #[test]
    fn invalid_file_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert!(WorkspaceState::load(&path).is_none());
    }
}
