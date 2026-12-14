//! Three-way merge of synced items.
//!
//! For every item we know three versions: this device's (`local`), the gist's (`remote`), and
//! the one both last agreed on (`base`, kept locally as a keyed hash). An item changed on only
//! one side takes that side's version; changed on both sides to different values, the newer
//! change wins and the item is reported as a conflict. Deletions are kept as tombstones so
//! other devices delete the item too, and pruned after [`TOMBSTONE_TTL_MS`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Hasher, Item, Items, label};

/// How long deletions are remembered (a device offline longer may bring an item back).
pub const TOMBSTONE_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tombstone {
    pub at: i64,
    pub device: String,
}

pub type Tombstones = BTreeMap<String, Tombstone>;

/// What to change on this device.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Set(Value),
    Delete,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub key: String,
    /// "Profile “web”", "Terminal settings"…
    pub label: String,
    /// The device whose version was kept.
    pub kept_from: String,
    /// The version kept was a deletion.
    pub kept_deletion: bool,
}

pub struct Input<'a> {
    pub base: &'a BTreeMap<String, String>,
    /// This device's items, stamped with when they changed.
    pub local: &'a Items,
    /// Deletions made on this device since the last sync (key → when noticed).
    pub local_deleted: &'a BTreeMap<String, i64>,
    pub remote: &'a Items,
    pub remote_deleted: &'a Tombstones,
    /// When the remote bundle was saved (for items that vanished without a tombstone).
    pub remote_saved_at: i64,
    /// Only keys for which this returns true are merged; the rest are kept as the gist has
    /// them (e.g. saved passwords, on a device that doesn't sync them).
    pub in_scope: &'a dyn Fn(&str) -> bool,
    /// First sync of this device: when both sides have different versions, take the gist's.
    pub joining: bool,
    pub device: &'a str,
    pub now: i64,
    pub hasher: &'a Hasher,
}

#[derive(Debug, Default)]
pub struct Output {
    pub items: Items,
    pub deleted: Tombstones,
    pub local_changes: BTreeMap<String, Change>,
    /// The merged result differs from what the gist holds.
    pub push: bool,
    /// Items whose version from this device goes to the gist.
    pub sent: usize,
    pub conflicts: Vec<Conflict>,
}

enum Side {
    Local,
    Remote,
}

pub fn merge(i: &Input<'_>) -> Output {
    let mut out = Output {
        items: Items::new(),
        deleted: i
            .remote_deleted
            .iter()
            .filter(|(_, t)| i.now - t.at < TOMBSTONE_TTL_MS)
            .map(|(k, t)| (k.clone(), t.clone()))
            .collect(),
        ..Default::default()
    };
    if out.deleted.len() != i.remote_deleted.len() {
        out.push = true;
    }

    let mut keys: BTreeSet<&String> = BTreeSet::new();
    keys.extend(i.local.keys());
    keys.extend(i.local_deleted.keys());
    keys.extend(i.remote.keys());
    keys.extend(i.remote_deleted.keys());
    keys.extend(i.base.keys());

    for key in keys {
        let remote = i.remote.get(key);
        if !(i.in_scope)(key) {
            if let Some(r) = remote {
                out.items.insert(key.clone(), r.clone());
            }
            continue;
        }
        let local = i.local.get(key);
        let base = i.base.get(key);
        let lh = local.map(|l| i.hasher.hash(&l.value));
        let rh = remote.map(|r| i.hasher.hash(&r.value));
        let local_changed = lh.as_ref() != base;
        let remote_changed = rh.as_ref() != base;

        let take = match (local_changed, remote_changed) {
            (false, false) => Side::Remote,
            (true, false) => Side::Local,
            (false, true) => Side::Remote,
            (true, true) if lh == rh => Side::Remote,
            (true, true) => {
                let local_at = local
                    .map(|l| l.updated_at)
                    .or_else(|| i.local_deleted.get(key).copied())
                    .unwrap_or(i.now);
                let remote_at = remote
                    .map(|r| r.updated_at)
                    .or_else(|| i.remote_deleted.get(key).map(|t| t.at))
                    .unwrap_or(i.remote_saved_at);
                let local_wins = !i.joining && local_at > remote_at;
                let (kept_from, kept_deletion) = if local_wins {
                    (i.device.to_owned(), local.is_none())
                } else {
                    let from = remote
                        .map(|r| r.device.clone())
                        .or_else(|| i.remote_deleted.get(key).map(|t| t.device.clone()))
                        .unwrap_or_else(|| "another device".into());
                    (from, remote.is_none())
                };
                // Joining: the gist's version simply replaces the defaults or old copy here.
                if !i.joining {
                    out.conflicts.push(Conflict {
                        key: key.clone(),
                        label: label(key, remote.or(local)),
                        kept_from,
                        kept_deletion,
                    });
                }
                if local_wins {
                    Side::Local
                } else {
                    Side::Remote
                }
            }
        };

        match take {
            Side::Remote => {
                if let Some(r) = remote {
                    out.items.insert(key.clone(), r.clone());
                }
                if lh != rh {
                    out.local_changes.insert(
                        key.clone(),
                        remote.map_or(Change::Delete, |r| Change::Set(r.value.clone())),
                    );
                }
            }
            Side::Local => {
                match local {
                    Some(l) => {
                        out.items.insert(key.clone(), l.clone());
                        out.deleted.remove(key);
                    }
                    None => {
                        let at = i.local_deleted.get(key).copied().unwrap_or(i.now);
                        out.deleted.insert(
                            key.clone(),
                            Tombstone {
                                at,
                                device: i.device.to_owned(),
                            },
                        );
                    }
                }
                if lh != rh {
                    out.push = true;
                    out.sent += 1;
                }
            }
        }
        // An item that exists wins over an older tombstone for it.
        if out.items.contains_key(key) && out.deleted.remove(key).is_some() {
            out.push = true;
        }
    }
    out
}

/// Item helper for tests and callers building items.
pub fn item(value: Value, updated_at: i64, device: &str) -> Item {
    Item {
        value,
        updated_at,
        device: device.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Case {
        base: BTreeMap<String, String>,
        local: Items,
        local_deleted: BTreeMap<String, i64>,
        remote: Items,
        remote_deleted: Tombstones,
        joining: bool,
        hasher: Hasher,
    }

    impl Case {
        fn new() -> Self {
            Self {
                base: BTreeMap::new(),
                local: Items::new(),
                local_deleted: BTreeMap::new(),
                remote: Items::new(),
                remote_deleted: Tombstones::new(),
                joining: false,
                hasher: Hasher::new(b"k"),
            }
        }
        /// Both sides and the base agree on `key = value`.
        fn synced(mut self, key: &str, value: Value) -> Self {
            self.base.insert(key.into(), self.hasher.hash(&value));
            self.local
                .insert(key.into(), item(value.clone(), 1, "here"));
            self.remote.insert(key.into(), item(value, 1, "there"));
            self
        }
        fn local(mut self, key: &str, value: Value, at: i64) -> Self {
            self.local.insert(key.into(), item(value, at, "here"));
            self
        }
        fn remote(mut self, key: &str, value: Value, at: i64) -> Self {
            self.remote.insert(key.into(), item(value, at, "there"));
            self
        }
        fn run(&self) -> Output {
            self.run_scoped(&|_| true)
        }
        fn run_scoped(&self, in_scope: &dyn Fn(&str) -> bool) -> Output {
            merge(&Input {
                base: &self.base,
                local: &self.local,
                local_deleted: &self.local_deleted,
                remote: &self.remote,
                remote_deleted: &self.remote_deleted,
                remote_saved_at: 50,
                in_scope,
                joining: self.joining,
                device: "here",
                now: 100,
                hasher: &self.hasher,
            })
        }
    }

    #[test]
    fn unchanged_does_nothing() {
        let out = Case::new().synced("profile:a", json!({"name": "a"})).run();
        assert!(!out.push);
        assert!(out.local_changes.is_empty());
        assert!(out.conflicts.is_empty());
        assert_eq!(out.items.len(), 1);
    }

    #[test]
    fn one_sided_changes_flow_both_ways() {
        let out = Case::new()
            .synced("profile:a", json!({"name": "a"}))
            .synced("profile:b", json!({"name": "b"}))
            .local("profile:a", json!({"name": "a2"}), 90)
            .remote("profile:b", json!({"name": "b2"}), 80)
            .local("profile:new", json!({"name": "n"}), 95)
            .run();
        assert!(out.push);
        assert_eq!(out.items["profile:a"].value, json!({"name": "a2"}));
        assert_eq!(out.items["profile:new"].value, json!({"name": "n"}));
        assert_eq!(
            out.local_changes,
            BTreeMap::from([("profile:b".into(), Change::Set(json!({"name": "b2"})))])
        );
        assert!(out.conflicts.is_empty());
    }

    #[test]
    fn deletions_make_tombstones_and_propagate() {
        // Deleted here: tombstone goes to the gist.
        let mut c = Case::new().synced("profile:a", json!(1));
        c.local.remove("profile:a");
        c.local_deleted.insert("profile:a".into(), 70);
        let out = c.run();
        assert!(out.push);
        assert!(!out.items.contains_key("profile:a"));
        assert_eq!(
            out.deleted["profile:a"],
            Tombstone {
                at: 70,
                device: "here".into()
            }
        );

        // Deleted elsewhere: delete here.
        let mut c = Case::new().synced("profile:a", json!(1));
        c.remote.remove("profile:a");
        c.remote_deleted.insert(
            "profile:a".into(),
            Tombstone {
                at: 60,
                device: "there".into(),
            },
        );
        let out = c.run();
        assert!(!out.push);
        assert_eq!(out.local_changes["profile:a"], Change::Delete);
        assert!(out.deleted.contains_key("profile:a"));
    }

    #[test]
    fn conflicts_take_the_newer_change() {
        let c = Case::new()
            .synced("settings:terminal", json!({"font_size": 13}))
            .local("settings:terminal", json!({"font_size": 14}), 90)
            .remote("settings:terminal", json!({"font_size": 15}), 80);
        let out = c.run();
        assert_eq!(
            out.items["settings:terminal"].value,
            json!({"font_size": 14})
        );
        assert!(out.push && out.local_changes.is_empty());
        assert_eq!(
            out.conflicts,
            [Conflict {
                key: "settings:terminal".into(),
                label: "Terminal settings".into(),
                kept_from: "here".into(),
                kept_deletion: false,
            }]
        );

        let c = Case::new()
            .synced("profile:a", json!({"name": "a"}))
            .local("profile:a", json!({"name": "mine"}), 70)
            .remote("profile:a", json!({"name": "theirs"}), 80);
        let out = c.run();
        assert!(!out.push);
        assert_eq!(
            out.local_changes["profile:a"],
            Change::Set(json!({"name": "theirs"}))
        );
        assert_eq!(out.conflicts[0].kept_from, "there");
        assert_eq!(out.conflicts[0].label, "Profile “theirs”");

        // Edited here, deleted there earlier: the edit wins and brings the item back.
        let mut c = Case::new()
            .synced("profile:a", json!(1))
            .local("profile:a", json!(2), 90);
        c.remote.remove("profile:a");
        c.remote_deleted.insert(
            "profile:a".into(),
            Tombstone {
                at: 60,
                device: "there".into(),
            },
        );
        let out = c.run();
        assert!(out.push);
        assert_eq!(out.items["profile:a"].value, json!(2));
        assert!(!out.deleted.contains_key("profile:a"));
    }

    #[test]
    fn same_change_on_both_sides_is_not_a_conflict() {
        let out = Case::new()
            .synced("profile:a", json!(1))
            .local("profile:a", json!(2), 90)
            .remote("profile:a", json!(2), 80)
            .run();
        assert!(out.conflicts.is_empty() && out.local_changes.is_empty() && !out.push);
    }

    #[test]
    fn joining_takes_the_gist_and_keeps_new_local_items() {
        let mut c = Case::new()
            .local("settings:terminal", json!({"font_size": 13}), 100)
            .remote("settings:terminal", json!({"font_size": 16}), 10)
            .local("profile:mine", json!({"name": "m"}), 100)
            .remote("profile:theirs", json!({"name": "t"}), 10);
        c.joining = true;
        let out = c.run();
        assert!(out.conflicts.is_empty());
        assert_eq!(
            out.items["settings:terminal"].value,
            json!({"font_size": 16})
        );
        assert!(out.items.contains_key("profile:mine") && out.items.contains_key("profile:theirs"));
        assert!(out.push);
        assert_eq!(out.local_changes.len(), 2);
    }

    #[test]
    fn out_of_scope_items_are_carried_through_untouched() {
        let out = Case::new()
            .remote("secret:x", json!("pw"), 10)
            .run_scoped(&|k| !k.starts_with("secret:"));
        assert!(out.items.contains_key("secret:x"));
        assert!(out.local_changes.is_empty() && !out.push);
    }

    #[test]
    fn old_tombstones_are_pruned() {
        let mut c = Case::new();
        c.remote_deleted.insert(
            "profile:old".into(),
            Tombstone {
                at: 100 - TOMBSTONE_TTL_MS,
                device: "x".into(),
            },
        );
        let out = c.run();
        assert!(out.deleted.is_empty() && out.push);
    }
}
