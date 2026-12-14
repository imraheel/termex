//! Import hosts from `~/.ssh/config` as profiles: a preview (what's new, changed, already
//! saved), then the import of the hosts the user picked.
//!
//! Imported profiles remember their alias (`imported_from = "ssh_config:<alias>"`), so a
//! later import updates them instead of adding copies.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::State;
use termex_config::{Group, Profile, ProfileAuth, ProfilesFile};
use termex_ssh::{ConfigHost, ConfigScan, scan_config};

use crate::commands::{CmdResult, CommandError};
use crate::profiles::ProfileStore;
use crate::ssh::home;

const SOURCE: &str = "ssh_config:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    New,
    /// Imported before; the config has changed since.
    Update,
    /// Imported before and unchanged.
    Same,
    /// A profile for the same user@host:port already exists (made by hand).
    Duplicate,
}

#[derive(Debug, Clone, Serialize)]
pub struct Existing {
    id: String,
    name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    alias: String,
    status: Status,
    /// The profile as it would be saved (jump hosts still as written in the config).
    profile: Profile,
    existing: Option<Existing>,
    /// For updates: which fields change.
    changes: Vec<String>,
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ImportPreview {
    path: String,
    candidates: Vec<Candidate>,
    /// Wildcard sections that were applied (not hosts themselves).
    patterns: Vec<String>,
}

fn config_path() -> std::path::PathBuf {
    home().join(".ssh/config")
}

/// Same connection: host (case-insensitive), port, user.
fn same_endpoint(p: &Profile, h: &ConfigHost) -> bool {
    p.host.eq_ignore_ascii_case(&h.host)
        && p.port.unwrap_or(22) == h.port.unwrap_or(22)
        && p.user == h.user
}

/// Copy the config's connection settings onto `p`; returns the names of fields that changed.
fn apply_host(p: &mut Profile, h: &ConfigHost) -> Vec<String> {
    let mut changes = Vec::new();
    let mut set = |name: &str, changed: bool| {
        if changed {
            changes.push(name.to_owned());
        }
    };
    set("host", p.host != h.host);
    p.host = h.host.clone();
    set("port", p.port != h.port);
    p.port = h.port;
    set("user", p.user != h.user);
    p.user = h.user.clone();
    set("key file", p.identity_file != h.identity_file);
    p.identity_file = h.identity_file.clone();
    set("keepalive", p.keepalive_interval != h.keepalive);
    p.keepalive_interval = h.keepalive;
    changes
}

/// Compare jump hosts as written, ignoring that saved ones may be profile ids.
fn jumps_as_written(p: &Profile, file: &ProfilesFile) -> Vec<String> {
    p.jump_hosts
        .iter()
        .map(|j| match file.profile(j) {
            Some(target) => target
                .imported_from
                .as_deref()
                .and_then(|s| s.strip_prefix(SOURCE))
                .unwrap_or(&target.name)
                .to_owned(),
            None => j.clone(),
        })
        .collect()
}

pub fn plan(file: &ProfilesFile, scan: &ConfigScan) -> Vec<Candidate> {
    scan.hosts
        .iter()
        .map(|h| {
            let source = format!("{SOURCE}{}", h.alias);
            if let Some(existing) = file
                .profiles
                .iter()
                .find(|p| p.imported_from.as_deref() == Some(&source))
            {
                let mut profile = existing.clone();
                let mut changes = apply_host(&mut profile, h);
                if jumps_as_written(existing, file) != h.jump {
                    changes.push("jump hosts".into());
                }
                profile.jump_hosts = h.jump.clone();
                return Candidate {
                    alias: h.alias.clone(),
                    status: if changes.is_empty() {
                        Status::Same
                    } else {
                        Status::Update
                    },
                    profile,
                    existing: Some(Existing {
                        id: existing.id.clone(),
                        name: existing.name.clone(),
                    }),
                    changes,
                    notes: h.notes.clone(),
                };
            }
            let mut profile = Profile {
                id: uuid::Uuid::new_v4().to_string(),
                name: h.alias.clone(),
                group: None,
                host: String::new(),
                port: None,
                user: None,
                identity_file: None,
                auth: ProfileAuth::Auto,
                jump_hosts: h.jump.clone(),
                keepalive_interval: None,
                color: None,
                favorite: false,
                imported_from: Some(source),
            };
            apply_host(&mut profile, h);
            let duplicate = file.profiles.iter().find(|p| same_endpoint(p, h));
            Candidate {
                alias: h.alias.clone(),
                status: if duplicate.is_some() {
                    Status::Duplicate
                } else {
                    Status::New
                },
                profile,
                existing: duplicate.map(|p| Existing {
                    id: p.id.clone(),
                    name: p.name.clone(),
                }),
                changes: Vec::new(),
                notes: h.notes.clone(),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GroupChoice {
    None,
    Existing {
        id: String,
    },
    /// Created (or reused, if a group with this name exists).
    New {
        name: String,
    },
}

#[derive(Debug, Serialize)]
pub struct ImportResult {
    profiles: ProfilesFile,
    added: usize,
    updated: usize,
}

/// Add/update the chosen aliases. Jump hosts that are other config hosts become references to
/// their profiles (imported now, or saved before); others stay as written.
pub fn apply(
    mut file: ProfilesFile,
    candidates: Vec<Candidate>,
    selected: &[String],
    group: GroupChoice,
) -> (ProfilesFile, usize, usize) {
    let picked = |c: &Candidate| selected.contains(&c.alias) && c.status != Status::Same;

    // Which profile each config alias ends up as.
    let ids: HashMap<String, String> = candidates
        .iter()
        .filter_map(|c| {
            let id = if picked(c) {
                c.profile.id.clone()
            } else {
                c.existing.as_ref()?.id.clone()
            };
            Some((c.alias.clone(), id))
        })
        .collect();

    let group_id = match group {
        GroupChoice::None => None,
        GroupChoice::Existing { id } => file.groups.iter().any(|g| g.id == id).then_some(id),
        GroupChoice::New { name } => {
            let name = name.trim().to_owned();
            match file
                .groups
                .iter()
                .find(|g| g.name.eq_ignore_ascii_case(&name))
            {
                Some(g) => Some(g.id.clone()),
                None if name.is_empty() => None,
                None => {
                    let id = uuid::Uuid::new_v4().to_string();
                    file.groups.push(Group {
                        id: id.clone(),
                        name,
                        collapsed: false,
                    });
                    Some(id)
                }
            }
        }
    };

    let (mut added, mut updated) = (0, 0);
    for c in candidates.into_iter().filter(|c| picked(c)) {
        let mut profile = c.profile;
        profile.jump_hosts = profile
            .jump_hosts
            .iter()
            .map(|hop| ids.get(hop).cloned().unwrap_or_else(|| hop.clone()))
            .collect();
        match c.status {
            Status::Update => {
                if let Some(slot) = file.profiles.iter_mut().find(|p| p.id == profile.id) {
                    *slot = profile;
                    updated += 1;
                }
            }
            _ => {
                profile.group = group_id.clone();
                file.profiles.push(profile);
                added += 1;
            }
        }
    }
    (file, added, updated)
}

#[tauri::command]
pub fn import_ssh_config_preview(store: State<'_, ProfileStore>) -> CmdResult<ImportPreview> {
    let path = config_path();
    let scan = scan_config(&path)
        .map_err(|e| CommandError::Other(format!("Could not read {}: {e}", path.display())))?;
    Ok(ImportPreview {
        path: path.display().to_string(),
        candidates: plan(&store.snapshot(), &scan),
        patterns: scan.patterns,
    })
}

#[tauri::command]
pub fn import_ssh_config_apply(
    app: tauri::AppHandle,
    store: State<'_, ProfileStore>,
    aliases: Vec<String>,
    group: GroupChoice,
) -> CmdResult<ImportResult> {
    let path = config_path();
    let scan = scan_config(&path)
        .map_err(|e| CommandError::Other(format!("Could not read {}: {e}", path.display())))?;
    let file = store.snapshot();
    let candidates = plan(&file, &scan);
    let (file, added, updated) = apply(file, candidates, &aliases, group);
    let profiles = store.save(file)?;
    crate::sync::changed(&app);
    tracing::info!(added, updated, "imported hosts from ssh config");
    Ok(ImportResult {
        profiles,
        added,
        updated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT_GROUP: &str = "SSH Config";

    fn host(alias: &str, host: &str, user: Option<&str>, jump: &[&str]) -> ConfigHost {
        ConfigHost {
            alias: alias.into(),
            host: host.into(),
            port: None,
            user: user.map(Into::into),
            identity_file: None,
            keepalive: None,
            jump: jump.iter().map(|s| s.to_string()).collect(),
            notes: Vec::new(),
        }
    }

    fn scan(hosts: Vec<ConfigHost>) -> ConfigScan {
        ConfigScan {
            hosts,
            patterns: Vec::new(),
        }
    }

    fn all(c: &[Candidate]) -> Vec<String> {
        c.iter().map(|c| c.alias.clone()).collect()
    }

    fn status(c: &[Candidate], alias: &str) -> Status {
        c.iter().find(|c| c.alias == alias).unwrap().status
    }

    #[test]
    fn imports_with_jump_hosts_as_references() {
        let s = scan(vec![
            host("bastion", "b.example.com", Some("me"), &[]),
            host("db", "10.0.0.9", Some("app"), &["bastion"]),
            host("api", "10.0.0.10", None, &["ops@gw.example.com:2222"]),
        ]);
        let file = ProfilesFile::default();
        let c = plan(&file, &s);
        assert!(c.iter().all(|c| c.status == Status::New));
        let (file, added, updated) = apply(
            file,
            c.clone(),
            &all(&c),
            GroupChoice::New {
                name: DEFAULT_GROUP.into(),
            },
        );
        assert_eq!((added, updated), (3, 0));
        assert_eq!(file.groups.len(), 1);
        let bastion = file.profiles.iter().find(|p| p.name == "bastion").unwrap();
        let db = file.profiles.iter().find(|p| p.name == "db").unwrap();
        assert_eq!(db.jump_hosts, std::slice::from_ref(&bastion.id));
        assert_eq!(db.group.as_ref(), Some(&file.groups[0].id));
        let api = file.profiles.iter().find(|p| p.name == "api").unwrap();
        assert_eq!(api.jump_hosts, ["ops@gw.example.com:2222"]);
        file.validate().unwrap();
    }

    #[test]
    fn jump_host_not_imported_stays_as_written() {
        let s = scan(vec![
            host("bastion", "b.example.com", None, &[]),
            host("db", "10.0.0.9", None, &["bastion"]),
        ]);
        let file = ProfilesFile::default();
        let c = plan(&file, &s);
        let (file, ..) = apply(file, c, &["db".into()], GroupChoice::None);
        assert_eq!(file.profiles.len(), 1);
        // Still resolvable at connect time through ~/.ssh/config.
        assert_eq!(file.profiles[0].jump_hosts, ["bastion"]);
    }

    #[test]
    fn reimport_updates_instead_of_duplicating() {
        let mut s = scan(vec![
            host("bastion", "b.example.com", None, &[]),
            host("web", "10.0.0.5", Some("deploy"), &["bastion"]),
        ]);
        let c = plan(&ProfilesFile::default(), &s);
        let (mut file, ..) = apply(
            ProfilesFile::default(),
            c.clone(),
            &all(&c),
            GroupChoice::None,
        );
        // User customizes the imported profile.
        let web = file.profiles.iter_mut().find(|p| p.name == "web").unwrap();
        web.name = "Web (prod)".into();
        web.favorite = true;

        // Nothing changed in the config: up to date (jump host compared as written).
        let c = plan(&file, &s);
        assert_eq!(status(&c, "web"), Status::Same, "{:?}", c);
        assert_eq!(status(&c, "bastion"), Status::Same);

        // The config changes.
        s.hosts[1].host = "10.0.0.6".into();
        let c = plan(&file, &s);
        assert_eq!(status(&c, "web"), Status::Update);
        assert_eq!(
            c.iter().find(|c| c.alias == "web").unwrap().changes,
            ["host"]
        );
        let (file, added, updated) = apply(file, c.clone(), &all(&c), GroupChoice::None);
        assert_eq!((added, updated), (0, 1));
        assert_eq!(file.profiles.len(), 2);
        let web = file.profiles.iter().find(|p| p.host == "10.0.0.6").unwrap();
        assert_eq!(web.name, "Web (prod)", "user's changes are kept");
        assert!(web.favorite);
        let bastion = file.profiles.iter().find(|p| p.name == "bastion").unwrap();
        assert_eq!(web.jump_hosts, std::slice::from_ref(&bastion.id));
    }

    #[test]
    fn hand_made_profile_is_a_duplicate() {
        let mut file = ProfilesFile::default();
        let c = plan(
            &file,
            &scan(vec![host("x", "a.example.com", Some("me"), &[])]),
        );
        let mut mine = c[0].profile.clone();
        mine.imported_from = None;
        mine.name = "My server".into();
        mine.host = "A.example.com".into();
        file.profiles.push(mine);

        let c = plan(
            &file,
            &scan(vec![
                host("x", "a.example.com", Some("me"), &[]),
                host("y", "a.example.com", Some("other"), &[]),
            ]),
        );
        assert_eq!(status(&c, "x"), Status::Duplicate);
        assert_eq!(c[0].existing.as_ref().unwrap().name, "My server");
        assert_eq!(status(&c, "y"), Status::New, "different user");
    }

    #[test]
    fn group_choices() {
        let s = scan(vec![host("a", "a", None, &[])]);
        let mut file = ProfilesFile::default();
        file.groups.push(Group {
            id: "g".into(),
            name: "SSH Config".into(),
            collapsed: false,
        });
        let c = plan(&file, &s);
        // A "new" group with an existing name reuses it.
        let (f, ..) = apply(
            file.clone(),
            c.clone(),
            &all(&c),
            GroupChoice::New {
                name: "ssh config".into(),
            },
        );
        assert_eq!(f.groups.len(), 1);
        assert_eq!(f.profiles[0].group.as_deref(), Some("g"));
        let (f, ..) = apply(
            file,
            c,
            &["a".into()],
            GroupChoice::Existing {
                id: "missing".into(),
            },
        );
        assert_eq!(f.profiles[0].group, None);
    }
}
