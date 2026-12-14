//! Saved connections (`profiles.toml`): groups and SSH profiles. Never contains secrets.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ConfigError;
use crate::atomic::{backup_invalid, write_atomic};

pub const PROFILES_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfilesFile {
    pub schema_version: u32,
    pub groups: Vec<Group>,
    pub profiles: Vec<Profile>,
}

impl Default for ProfilesFile {
    fn default() -> Self {
        Self {
            schema_version: PROFILES_SCHEMA_VERSION,
            groups: Vec::new(),
            profiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Collapsed in the sidebar.
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
}

/// Login methods to try (mirrors `termex_ssh::AuthMethod`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileAuth {
    #[default]
    Auto,
    Agent,
    PublicKey,
    Password,
    KeyboardInteractive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Group id; `None` = ungrouped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Hostname, IP address, or an alias from `~/.ssh/config`.
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    #[serde(default, skip_serializing_if = "is_auto")]
    pub auth: ProfileAuth,
    /// Jump hosts in order: ids of other profiles, or inline `user@host:port`. Empty means
    /// "as `~/.ssh/config` says" (its `ProxyJump`, if any).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jump_hosts: Vec<String>,
    /// Seconds between keepalives; `None` = ssh config / default (30 s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keepalive_interval: Option<u32>,
    /// Tag color, `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub favorite: bool,
    /// Where an imported profile came from (e.g. `ssh_config:web`), for re-import de-dupe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_from: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_auto(a: &ProfileAuth) -> bool {
    *a == ProfileAuth::Auto
}

/// Problems that make a profiles file unsavable, one message per problem.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", .0.join("; "))]
pub struct ValidationError(pub Vec<String>);

pub struct LoadedProfiles {
    pub profiles: ProfilesFile,
    /// Set when the file existed but couldn't be used.
    pub warning: Option<String>,
}

impl ProfilesFile {
    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// Fix what can be fixed silently: trims text, drops references to missing groups,
    /// removes duplicate group/profile ids (first wins) and invalid colors.
    pub fn sanitized(mut self) -> Self {
        self.schema_version = PROFILES_SCHEMA_VERSION;
        let mut seen = HashSet::new();
        self.groups.retain(|g| seen.insert(g.id.clone()));
        for g in &mut self.groups {
            g.name = g.name.trim().to_owned();
        }
        let groups: HashSet<String> = self.groups.iter().map(|g| g.id.clone()).collect();
        let mut seen = HashSet::new();
        self.profiles.retain(|p| seen.insert(p.id.clone()));
        let trim_opt = |v: &mut Option<String>| {
            *v = v
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(Into::into);
        };
        for p in &mut self.profiles {
            p.name = p.name.trim().to_owned();
            p.host = p.host.trim().to_owned();
            trim_opt(&mut p.user);
            trim_opt(&mut p.identity_file);
            if p.group.as_ref().is_some_and(|g| !groups.contains(g)) {
                p.group = None;
            }
            if p.color.as_ref().is_some_and(|c| !is_hex_color(c)) {
                p.color = None;
            }
            if p.port == Some(0) {
                p.port = None;
            }
            p.jump_hosts = p
                .jump_hosts
                .iter()
                .map(|j| j.trim().to_owned())
                .filter(|j| !j.is_empty())
                .collect();
        }
        self
    }

    /// Checks that need the user to fix something. Inline jump host syntax is checked by the
    /// caller (it needs the SSH target parser).
    pub fn validate(&self) -> Result<(), ValidationError> {
        let mut problems = Vec::new();
        for g in &self.groups {
            if g.name.is_empty() {
                problems.push("a group has no name".to_string());
            }
        }
        for p in &self.profiles {
            let name = if p.name.is_empty() { &p.host } else { &p.name };
            if p.name.is_empty() {
                problems.push(format!("profile for '{}' needs a name", p.host));
            }
            if p.host.is_empty() {
                problems.push(format!("'{name}' needs a host"));
            }
            if p.jump_hosts.iter().any(|j| j == &p.id) {
                problems.push(format!("'{name}' can't be its own jump host"));
            }
        }
        if let Some(cycle) = self.jump_cycle() {
            problems.push(format!("jump hosts form a loop: {}", cycle.join(" → ")));
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(ValidationError(problems))
        }
    }

    /// Profiles reached through jump host references, in connection order, for `id`
    /// (deepest first: if web jumps via b2, and b2 via b1, then `[b1, b2]`). Inline entries
    /// are returned as `Err(spec)`.
    pub fn jump_chain(&self, id: &str) -> Vec<Result<&Profile, &str>> {
        let mut chain = Vec::new();
        let mut visiting = HashSet::new();
        self.collect_jumps(id, &mut chain, &mut visiting);
        chain
    }

    fn collect_jumps<'a>(
        &'a self,
        id: &str,
        chain: &mut Vec<Result<&'a Profile, &'a str>>,
        visiting: &mut HashSet<String>,
    ) {
        let Some(p) = self.profile(id) else { return };
        if !visiting.insert(id.to_owned()) {
            return; // loop; `validate` reports it
        }
        for j in &p.jump_hosts {
            match self.profile(j) {
                Some(hop) => {
                    self.collect_jumps(&hop.id, chain, visiting);
                    chain.push(Ok(hop));
                }
                None => chain.push(Err(j.as_str())),
            }
        }
        visiting.remove(id);
    }

    fn jump_cycle(&self) -> Option<Vec<String>> {
        let edges: HashMap<&str, Vec<&str>> = self
            .profiles
            .iter()
            .map(|p| {
                let to = p
                    .jump_hosts
                    .iter()
                    .filter(|j| self.profile(j).is_some())
                    .map(String::as_str)
                    .collect();
                (p.id.as_str(), to)
            })
            .collect();
        fn visit<'a>(
            node: &'a str,
            edges: &HashMap<&'a str, Vec<&'a str>>,
            path: &mut Vec<&'a str>,
            done: &mut HashSet<&'a str>,
        ) -> Option<Vec<&'a str>> {
            if let Some(pos) = path.iter().position(|n| *n == node) {
                let mut cycle = path[pos..].to_vec();
                cycle.push(node);
                return Some(cycle);
            }
            if !done.insert(node) {
                return None;
            }
            path.push(node);
            for next in edges.get(node).into_iter().flatten() {
                if let Some(c) = visit(next, edges, path, done) {
                    return Some(c);
                }
            }
            path.pop();
            None
        }
        let mut done = HashSet::new();
        for p in &self.profiles {
            if let Some(cycle) = visit(&p.id, &edges, &mut Vec::new(), &mut done) {
                let name = |id: &str| self.profile(id).map(|p| p.name.clone()).unwrap_or_default();
                return Some(cycle.into_iter().map(name).collect());
            }
        }
        None
    }

    pub fn load(path: &Path) -> LoadedProfiles {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return LoadedProfiles {
                    profiles: Self::default(),
                    warning: None,
                };
            }
            Err(e) => {
                return LoadedProfiles {
                    profiles: Self::default(),
                    warning: Some(format!("Could not read {}: {e}", path.display())),
                };
            }
        };
        match toml::from_str::<ProfilesFile>(&text) {
            Ok(p) => LoadedProfiles {
                profiles: p.sanitized(),
                warning: None,
            },
            Err(e) => {
                // Keep a copy: saving later would otherwise overwrite the user's file.
                let saved = backup_invalid(path)
                    .map(|p| format!(" A copy was saved to {}.", p.display()))
                    .unwrap_or_default();
                tracing::warn!(path = %path.display(), error = %e, "invalid profiles file");
                LoadedProfiles {
                    profiles: Self::default(),
                    warning: Some(format!(
                        "{} has an error and was not loaded: {e}.{saved}",
                        path.display()
                    )),
                }
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let text = toml::to_string_pretty(self)?;
        write_atomic(path, text.as_bytes()).map_err(|source| ConfigError::Write {
            path: path.to_owned(),
            source,
        })
    }
}

fn is_hex_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, jumps: &[&str]) -> Profile {
        Profile {
            id: id.into(),
            name: id.to_uppercase(),
            group: None,
            host: format!("{id}.example.com"),
            port: None,
            user: None,
            identity_file: None,
            auth: ProfileAuth::Auto,
            jump_hosts: jumps.iter().map(|s| s.to_string()).collect(),
            keepalive_interval: None,
            color: None,
            favorite: false,
            imported_from: None,
        }
    }

    fn file(profiles: Vec<Profile>) -> ProfilesFile {
        ProfilesFile {
            profiles,
            ..Default::default()
        }
    }

    #[test]
    fn roundtrips_through_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let mut f = file(vec![
            Profile {
                group: Some("g1".into()),
                port: Some(2222),
                user: Some("deploy".into()),
                auth: ProfileAuth::PublicKey,
                color: Some("#e5484d".into()),
                favorite: true,
                ..profile("web", &["bastion"])
            },
            profile("bastion", &[]),
        ]);
        f.groups.push(Group {
            id: "g1".into(),
            name: "Production".into(),
            collapsed: false,
        });
        f.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("auth = \"public_key\""), "{text}");
        assert!(
            !text.contains("favorite = false"),
            "defaults are omitted:\n{text}"
        );
        let loaded = ProfilesFile::load(&path);
        assert_eq!(loaded.warning, None);
        assert_eq!(loaded.profiles, f);
    }

    #[test]
    fn sanitizes() {
        let mut bad = profile("a", &[" b ", ""]);
        bad.group = Some("missing".into());
        bad.color = Some("red".into());
        bad.user = Some("  ".into());
        bad.port = Some(0);
        bad.name = "  A  ".into();
        let f = file(vec![bad, profile("a", &[]), profile("b", &[])]).sanitized();
        assert_eq!(f.profiles.len(), 2, "duplicate id dropped");
        let a = &f.profiles[0];
        assert_eq!(a.group, None);
        assert_eq!(a.color, None);
        assert_eq!(a.user, None);
        assert_eq!(a.port, None);
        assert_eq!(a.name, "A");
        assert_eq!(a.jump_hosts, ["b"]);
    }

    #[test]
    fn validates() {
        let mut nameless = profile("x", &[]);
        nameless.name.clear();
        nameless.host.clear();
        let err = file(vec![nameless, profile("self", &["self"])])
            .validate()
            .unwrap_err();
        assert_eq!(err.0.len(), 4, "{err}");
        assert!(
            file(vec![profile("a", &["b"]), profile("b", &[])])
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn detects_jump_loops() {
        let f = file(vec![
            profile("a", &["b"]),
            profile("b", &["c"]),
            profile("c", &["a"]),
        ]);
        let err = f.validate().unwrap_err().to_string();
        assert!(
            err.contains("jump hosts form a loop: A → B → C → A"),
            "{err}"
        );
        // Still safe to ask for the chain.
        assert!(f.jump_chain("a").len() <= 3);
    }

    #[test]
    fn jump_chain_flattens_nested_and_inline() {
        let f = file(vec![
            profile("web", &["b2", "ops@gw:2022"]),
            profile("b2", &["b1"]),
            profile("b1", &[]),
        ]);
        let chain: Vec<String> = f
            .jump_chain("web")
            .into_iter()
            .map(|h| match h {
                Ok(p) => p.id.clone(),
                Err(inline) => format!("inline:{inline}"),
            })
            .collect();
        assert_eq!(chain, ["b1", "b2", "inline:ops@gw:2022"]);
        assert!(f.jump_chain("b1").is_empty());
    }

    #[test]
    fn invalid_file_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        std::fs::write(&path, "[[profiles]\nbroken").unwrap();
        let loaded = ProfilesFile::load(&path);
        assert!(loaded.profiles.profiles.is_empty());
        assert!(loaded.warning.unwrap().contains("A copy was saved"));
    }
}
