//! Synced data as items: `profile:<id>`, `group:<id>`, `scheme:<id>`, `settings:<section>`,
//! `secret:<key>`. Each carries when and on which device it last changed.

use std::collections::BTreeMap;

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;

pub const KINDS: &[&str] = &["profile", "group", "scheme", "settings", "secret"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub value: Value,
    /// Milliseconds since the epoch.
    pub updated_at: i64,
    /// Name of the device that made the change.
    pub device: String,
}

pub type Items = BTreeMap<String, Item>;

/// Everything synced, as stored (encrypted) in the gist.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bundle {
    pub format: u32,
    pub saved_at: i64,
    pub saved_by: String,
    pub items: Items,
    /// Deleted items, so other devices delete them too.
    #[serde(default)]
    pub deleted: crate::merge::Tombstones,
}

pub const BUNDLE_FORMAT: u32 = 1;

pub fn kind_of(key: &str) -> &str {
    key.split_once(':').map_or(key, |(k, _)| k)
}

/// JSON with object keys sorted, so equal values always hash the same.
pub fn canonical(v: &Value) -> String {
    fn write(v: &Value, out: &mut String) {
        match v {
            Value::Object(m) => {
                out.push('{');
                let mut keys: Vec<_> = m.keys().collect();
                keys.sort();
                for (i, k) in keys.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(k.clone()).to_string());
                    out.push(':');
                    write(&m[k], out);
                }
                out.push('}');
            }
            Value::Array(a) => {
                out.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(x, out);
                }
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut s = String::new();
    write(v, &mut s);
    s
}

/// Keyed fingerprints of item values: the local sync state records what was synced without
/// holding (or making guessable) any value, passwords included. The key is random per
/// device, kept in the Keychain, and survives passphrase changes.
pub struct Hasher(Hmac<Sha256>);

impl Hasher {
    pub fn new(key: &[u8]) -> Self {
        Self(Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key size"))
    }

    pub fn hash(&self, value: &Value) -> String {
        let mut mac = self.0.clone();
        mac.update(b"termex-sync item\0");
        mac.update(canonical(value).as_bytes());
        let bytes = mac.finalize().into_bytes();
        bytes[..16].iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// A short human name for an item (conflict reports).
pub fn label(key: &str, item: Option<&Item>) -> String {
    let name = item
        .and_then(|i| i.value.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let (kind, id) = key.split_once(':').unwrap_or((key, ""));
    match kind {
        "profile" => name.map_or_else(|| "A profile".into(), |n| format!("Profile “{n}”")),
        "group" => name.map_or_else(|| "A group".into(), |n| format!("Group “{n}”")),
        "scheme" => name.map_or_else(
            || "A color scheme".into(),
            |n| format!("Color scheme “{n}”"),
        ),
        "settings" => format!("{} settings", capitalize(id)),
        "secret" => "A saved password".into(),
        _ => key.into(),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_json_ignores_key_order() {
        let a: Value =
            serde_json::from_str(r#"{"b":1,"a":{"y":[1,{"q":2,"p":1}],"x":"s"}}"#).unwrap();
        let b: Value =
            serde_json::from_str(r#"{"a":{"x":"s","y":[1,{"p":1,"q":2}]},"b":1}"#).unwrap();
        assert_eq!(canonical(&a), canonical(&b));
        assert_eq!(
            canonical(&a),
            r#"{"a":{"x":"s","y":[1,{"p":1,"q":2}]},"b":1}"#
        );
        let h = Hasher::new(b"key");
        assert_eq!(h.hash(&a), h.hash(&b));
        assert_ne!(h.hash(&a), Hasher::new(b"other").hash(&a));
        assert_ne!(h.hash(&a), h.hash(&json!({"b": 2})));
    }

    #[test]
    fn labels() {
        let item = |v: Value| Item {
            value: v,
            updated_at: 0,
            device: "d".into(),
        };
        assert_eq!(
            label("profile:1", Some(&item(json!({"name": "web"})))),
            "Profile “web”"
        );
        assert_eq!(label("settings:terminal", None), "Terminal settings");
        assert_eq!(
            label("secret:ssh-password:a@b:22", None),
            "A saved password"
        );
        assert_eq!(kind_of("settings:terminal"), "settings");
    }
}
