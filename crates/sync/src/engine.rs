//! One sync round, independent of where the data lives (the app implements [`LocalData`]) and
//! of the server (the gist implements [`SyncBackend`]).

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::envelope::{Crypto, Meta};
use crate::merge::{self, Change, Conflict, Input};
use crate::model::{BUNDLE_FORMAT, Bundle, Hasher, Item, Items, KINDS, kind_of};
use crate::{Result, SyncError};

/// The gist's files as fetched.
#[derive(Debug, Clone)]
pub struct RemoteFiles {
    pub meta: String,
    /// `None` until the first push.
    pub data: Option<String>,
    /// Revision id; pushes must name the revision they are based on.
    pub version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PushOutcome {
    Pushed {
        version: String,
    },
    /// Someone pushed since `expected_version`: fetch and merge again.
    Stale,
}

pub trait SyncBackend {
    fn fetch(&self) -> impl Future<Output = Result<RemoteFiles>> + Send;
    fn push(
        &self,
        data: &str,
        expected_version: &str,
    ) -> impl Future<Output = Result<PushOutcome>> + Send;
}

/// This device's synced data, as items (`profile:<id>` → JSON).
pub struct Snapshot {
    pub values: BTreeMap<String, Value>,
    /// Saved passwords could be read (false while the vault is locked): when false, they are
    /// left out of this round rather than looking deleted.
    pub secrets_readable: bool,
}

pub trait LocalData {
    /// Read everything synced. `secret_keys`: saved-password keys to look up besides the ones
    /// this device's profiles use (those the gist or the last sync know about).
    fn snapshot(&self, secret_keys: &BTreeSet<String>) -> Result<Snapshot>;
    /// Write changes that came from other devices.
    fn apply(&self, changes: &BTreeMap<String, Change>) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    /// Hash of the changed value, or "" for a deletion.
    pub hash: String,
    /// When the change was first noticed.
    pub at: i64,
}

/// What this device remembers between syncs (`sync.json`; holds no item values).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncState {
    /// Hash of each item as of the last successful sync.
    pub base: BTreeMap<String, String>,
    /// Local changes not yet synced.
    pub pending: BTreeMap<String, Pending>,
    /// Gist revision of the last sync.
    pub version: Option<String>,
    /// Milliseconds since the epoch.
    pub last_sync: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Items changed here by other devices.
    pub received: usize,
    /// Items sent from this device.
    pub sent: usize,
    pub conflicts: Vec<Conflict>,
    /// Items in the gist now.
    pub items: usize,
    pub at: i64,
}

pub struct Round<'a> {
    pub crypto: &'a Crypto,
    pub hasher: &'a Hasher,
    pub device: &'a str,
    pub include_secrets: bool,
    pub now: i64,
}

const ATTEMPTS: usize = 4;

/// Fetch, merge, apply, push. `state` is updated even when this fails (local changes noticed
/// keep their time), so save it either way.
pub async fn sync<B: SyncBackend, L: LocalData>(
    backend: &B,
    local: &L,
    state: &mut SyncState,
    round: &Round<'_>,
) -> Result<Report> {
    let hasher = round.hasher;
    let mut received = 0;
    let mut conflicts = Vec::new();
    for _ in 0..ATTEMPTS {
        let remote = backend.fetch().await?;
        let meta = Meta::parse(&remote.meta)?;
        if meta.kdf.salt != round.crypto.meta.kdf.salt {
            return Err(SyncError::PassphraseChanged);
        }
        let bundle = match remote.data.as_deref().map(str::trim) {
            Some(d) if !d.is_empty() => round.crypto.open(d)?,
            _ => Bundle {
                format: BUNDLE_FORMAT,
                saved_at: 0,
                saved_by: String::new(),
                items: Items::new(),
                deleted: Default::default(),
            },
        };
        let first_push = remote.data.as_deref().is_none_or(|d| d.trim().is_empty());

        let secret_keys: BTreeSet<String> = bundle
            .items
            .keys()
            .chain(bundle.deleted.keys())
            .chain(state.base.keys())
            .filter(|k| kind_of(k) == "secret")
            .cloned()
            .collect();
        let snap = local.snapshot(&secret_keys)?;
        let secrets = round.include_secrets && snap.secrets_readable;
        let in_scope = |k: &str| {
            let kind = kind_of(k);
            KINDS.contains(&kind) && (kind != "secret" || secrets)
        };

        // Stamp local changes with when they were first noticed.
        let mut local_items = Items::new();
        let mut local_deleted = BTreeMap::new();
        for (k, v) in &snap.values {
            if !in_scope(k) {
                continue;
            }
            let h = hasher.hash(v);
            let at = if state.base.get(k) == Some(&h) {
                state.pending.remove(k);
                0
            } else {
                note(&mut state.pending, k, h, round.now)
            };
            local_items.insert(
                k.clone(),
                Item {
                    value: v.clone(),
                    updated_at: at,
                    device: round.device.to_owned(),
                },
            );
        }
        for k in state.base.keys() {
            if in_scope(k) && !snap.values.contains_key(k) {
                let at = note(&mut state.pending, k, String::new(), round.now);
                local_deleted.insert(k.clone(), at);
            }
        }
        state.pending.retain(|k, _| {
            !in_scope(k) || local_items.contains_key(k) || local_deleted.contains_key(k)
        });

        let out = merge::merge(&Input {
            base: &state.base,
            local: &local_items,
            local_deleted: &local_deleted,
            remote: &bundle.items,
            remote_deleted: &bundle.deleted,
            remote_saved_at: bundle.saved_at,
            in_scope: &in_scope,
            joining: state.last_sync.is_none(),
            device: round.device,
            now: round.now,
            hasher,
        });

        if !out.local_changes.is_empty() {
            local.apply(&out.local_changes)?;
            received += out.local_changes.len();
            // This device now has the gist's version of these: that's the new common base.
            for (k, change) in &out.local_changes {
                match change {
                    Change::Set(v) => state.base.insert(k.clone(), hasher.hash(v)),
                    Change::Delete => state.base.remove(k),
                };
                state.pending.remove(k);
            }
        }
        conflicts.extend(out.conflicts.iter().cloned());

        let version = if out.push || first_push {
            let next = Bundle {
                format: BUNDLE_FORMAT,
                saved_at: round.now,
                saved_by: round.device.to_owned(),
                items: out.items.clone(),
                deleted: out.deleted.clone(),
            };
            let data = round.crypto.seal(&next)?;
            match backend.push(&data, &remote.version).await? {
                PushOutcome::Pushed { version } => version,
                PushOutcome::Stale => continue,
            }
        } else {
            remote.version.clone()
        };

        // Success: what the gist holds is now the base for everything in scope.
        state.base.retain(|k, _| !in_scope(k));
        for (k, item) in &out.items {
            if in_scope(k) {
                state.base.insert(k.clone(), hasher.hash(&item.value));
            }
        }
        state.pending.retain(|k, _| !in_scope(k));
        state.version = Some(version);
        state.last_sync = Some(round.now);
        // Two devices conflicting over the same item in several attempts: report it once.
        conflicts.dedup_by(|a, b| a.key == b.key);
        return Ok(Report {
            received,
            sent: out.sent,
            conflicts,
            items: out.items.len(),
            at: round.now,
        });
    }
    Err(SyncError::Busy)
}

fn note(pending: &mut BTreeMap<String, Pending>, key: &str, hash: String, now: i64) -> i64 {
    match pending.get(key) {
        Some(p) if p.hash == hash => p.at,
        _ => {
            pending.insert(key.to_owned(), Pending { hash, at: now });
            now
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::TEST_KDF;
    use serde_json::json;
    use std::sync::Mutex;

    /// An in-memory gist.
    #[derive(Default)]
    struct Mem {
        files: Mutex<(String, Option<String>, u32)>,
        /// Simulate another device pushing between our fetch and push, this many times.
        interleave: Mutex<u32>,
    }

    impl Mem {
        fn new(meta: &Meta) -> Self {
            let m = Self::default();
            m.files.lock().unwrap().0 = meta.to_json();
            m
        }
        fn data(&self) -> Option<String> {
            self.files.lock().unwrap().1.clone()
        }
    }

    impl SyncBackend for Mem {
        async fn fetch(&self) -> Result<RemoteFiles> {
            let f = self.files.lock().unwrap();
            Ok(RemoteFiles {
                meta: f.0.clone(),
                data: f.1.clone(),
                version: f.2.to_string(),
            })
        }
        async fn push(&self, data: &str, expected: &str) -> Result<PushOutcome> {
            let mut f = self.files.lock().unwrap();
            let mut inter = self.interleave.lock().unwrap();
            if *inter > 0 {
                *inter -= 1;
                f.2 += 1; // someone else's revision (same content, for simplicity)
            }
            if f.2.to_string() != expected {
                return Ok(PushOutcome::Stale);
            }
            f.1 = Some(data.to_owned());
            f.2 += 1;
            Ok(PushOutcome::Pushed {
                version: f.2.to_string(),
            })
        }
    }

    /// A device's data.
    #[derive(Default)]
    struct Device {
        values: Mutex<BTreeMap<String, Value>>,
        secrets_locked: bool,
        applied: Mutex<Vec<String>>,
    }

    impl Device {
        fn with(items: &[(&str, Value)]) -> Self {
            let d = Self::default();
            for (k, v) in items {
                d.set(k, v.clone());
            }
            d
        }
        fn set(&self, k: &str, v: Value) {
            self.values.lock().unwrap().insert(k.into(), v);
        }
        fn remove(&self, k: &str) {
            self.values.lock().unwrap().remove(k);
        }
        fn get(&self, k: &str) -> Option<Value> {
            self.values.lock().unwrap().get(k).cloned()
        }
    }

    impl LocalData for Device {
        fn snapshot(&self, _: &BTreeSet<String>) -> Result<Snapshot> {
            let mut values = self.values.lock().unwrap().clone();
            if self.secrets_locked {
                values.retain(|k, _| kind_of(k) != "secret");
            }
            Ok(Snapshot {
                values,
                secrets_readable: !self.secrets_locked,
            })
        }
        fn apply(&self, changes: &BTreeMap<String, Change>) -> Result<()> {
            let mut v = self.values.lock().unwrap();
            for (k, c) in changes {
                self.applied.lock().unwrap().push(k.clone());
                match c {
                    Change::Set(x) => v.insert(k.clone(), x.clone()),
                    Change::Delete => v.remove(k),
                };
            }
            Ok(())
        }
    }

    struct Peer {
        name: &'static str,
        data: Device,
        state: SyncState,
        secrets: bool,
        hasher: Hasher,
    }

    impl Peer {
        fn new(name: &'static str, data: Device) -> Self {
            Self {
                name,
                data,
                state: SyncState::default(),
                secrets: true,
                hasher: Hasher::new(name.as_bytes()),
            }
        }
        async fn sync(&mut self, gist: &Mem, crypto: &Crypto, now: i64) -> Result<Report> {
            sync(
                gist,
                &self.data,
                &mut self.state,
                &Round {
                    crypto,
                    hasher: &self.hasher,
                    device: self.name,
                    include_secrets: self.secrets,
                    now,
                },
            )
            .await
        }
    }

    #[tokio::test]
    async fn two_devices_converge() {
        let crypto = Crypto::create("pw", TEST_KDF).unwrap();
        let gist = Mem::new(&crypto.meta);
        let mut a = Peer::new(
            "A",
            Device::with(&[
                ("profile:1", json!({"name": "web", "host": "10.0.0.1"})),
                ("settings:terminal", json!({"font_size": 15})),
                ("secret:ssh-password:u@web:22", json!("hunter2")),
            ]),
        );
        let r = a.sync(&gist, &crypto, 1000).await.unwrap();
        assert_eq!((r.sent, r.received, r.items), (3, 0, 3));
        assert!(gist.data().is_some());

        // B joins with defaults and its own profile: gets A's settings, keeps its profile.
        let mut b = Peer::new(
            "B",
            Device::with(&[
                ("profile:2", json!({"name": "db"})),
                ("settings:terminal", json!({"font_size": 13})),
            ]),
        );
        let b_crypto = Crypto::derive("pw", Meta::parse(&crypto.meta.to_json()).unwrap()).unwrap();
        let r = b.sync(&gist, &b_crypto, 2000).await.unwrap();
        assert!(r.conflicts.is_empty());
        assert_eq!(
            b.data.get("settings:terminal"),
            Some(json!({"font_size": 15}))
        );
        assert_eq!(
            b.data.get("secret:ssh-password:u@web:22"),
            Some(json!("hunter2"))
        );
        assert_eq!(r.sent, 1); // profile:2

        // A picks up B's profile; nothing to push.
        let before = gist.files.lock().unwrap().2;
        let r = a.sync(&gist, &crypto, 3000).await.unwrap();
        assert_eq!((r.received, r.sent), (1, 0));
        assert_eq!(a.data.get("profile:2"), Some(json!({"name": "db"})));
        assert_eq!(
            gist.files.lock().unwrap().2,
            before,
            "no push when nothing changed"
        );

        // Edits and deletions flow; a clash is resolved by time and reported on both.
        a.data.remove("profile:2");
        a.data.set("settings:terminal", json!({"font_size": 18}));
        a.sync(&gist, &crypto, 4000).await.unwrap();
        b.data.set("settings:terminal", json!({"font_size": 11}));
        // B changed the font before A synced (noticed at 3500): A's newer change wins.
        b.state.pending.insert(
            "settings:terminal".into(),
            Pending {
                hash: b.hasher.hash(&json!({"font_size": 11})),
                at: 3500,
            },
        );
        let r = b.sync(&gist, &b_crypto, 5000).await.unwrap();
        assert_eq!(b.data.get("profile:2"), None);
        assert_eq!(
            b.data.get("settings:terminal"),
            Some(json!({"font_size": 18}))
        );
        assert_eq!(r.conflicts.len(), 1);
        assert_eq!(r.conflicts[0].kept_from, "A");

        // Settled: both sync with nothing to do.
        for p in [&mut a, &mut b] {
            let c = if p.name == "A" { &crypto } else { &b_crypto };
            let r = p.sync(&gist, c, 6000).await.unwrap();
            assert_eq!((r.received, r.sent), (0, 0), "{}", p.name);
            assert!(p.state.pending.is_empty());
        }
        assert_eq!(
            *a.data.values.lock().unwrap(),
            *b.data.values.lock().unwrap()
        );
    }

    #[tokio::test]
    async fn locked_or_unsynced_secrets_are_never_deleted() {
        let crypto = Crypto::create("pw", TEST_KDF).unwrap();
        let gist = Mem::new(&crypto.meta);
        let mut a = Peer::new("A", Device::with(&[("secret:k", json!("pw"))]));
        a.sync(&gist, &crypto, 1).await.unwrap();

        // B doesn't sync passwords: doesn't get them, and doesn't delete them.
        let mut b = Peer::new("B", Device::with(&[("profile:1", json!(1))]));
        b.secrets = false;
        b.sync(&gist, &crypto, 2).await.unwrap();
        assert_eq!(b.data.get("secret:k"), None);

        // A's vault is locked now: its password isn't readable, and isn't treated as deleted.
        let mut a2 = Peer::new(
            "A",
            Device {
                secrets_locked: true,
                ..Device::with(&[("secret:k", json!("pw"))])
            },
        );
        a2.state = a.state.clone();
        a2.sync(&gist, &crypto, 3).await.unwrap();

        let mut c = Peer::new("C", Device::default());
        c.sync(&gist, &crypto, 4).await.unwrap();
        assert_eq!(c.data.get("secret:k"), Some(json!("pw")));
        assert_eq!(c.data.get("profile:1"), Some(json!(1)));
    }

    #[tokio::test]
    async fn retries_when_another_device_pushes_first() {
        let crypto = Crypto::create("pw", TEST_KDF).unwrap();
        let gist = Mem::new(&crypto.meta);
        let mut a = Peer::new("A", Device::with(&[("profile:1", json!(1))]));
        *gist.interleave.lock().unwrap() = 2;
        a.sync(&gist, &crypto, 1).await.unwrap();
        assert!(gist.data().is_some());

        *gist.interleave.lock().unwrap() = 10;
        a.data.set("profile:1", json!(2));
        assert!(matches!(
            a.sync(&gist, &crypto, 2).await,
            Err(SyncError::Busy)
        ));
        // The change is remembered with its original time.
        assert_eq!(a.state.pending["profile:1"].at, 2);
        *gist.interleave.lock().unwrap() = 0;
        a.sync(&gist, &crypto, 3).await.unwrap();
        assert!(a.state.pending.is_empty());
    }

    #[tokio::test]
    async fn wrong_or_changed_passphrase() {
        let crypto = Crypto::create("pw", TEST_KDF).unwrap();
        let gist = Mem::new(&crypto.meta);
        Peer::new("A", Device::with(&[("profile:1", json!(1))]))
            .sync(&gist, &crypto, 1)
            .await
            .unwrap();
        let wrong = Crypto::derive("nope", crypto.meta.clone()).unwrap();
        let mut b = Peer::new("B", Device::default());
        assert!(matches!(
            b.sync(&gist, &wrong, 2).await,
            Err(SyncError::WrongPassphrase)
        ));
        assert!(b.data.applied.lock().unwrap().is_empty());

        let other = Crypto::create("pw", TEST_KDF).unwrap();
        assert!(matches!(
            b.sync(&gist, &other, 3).await,
            Err(SyncError::PassphraseChanged)
        ));
    }
}
