//! The Gist backend against a small fake of the GitHub API (plain HTTP on localhost): request
//! shapes, auth, truncated files, revisions, and two devices syncing through it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use termex_secrets::KdfParams;
use termex_sync::{
    Change, Crypto, GistBackend, GitHub, Hasher, LocalData, Meta, Round, Snapshot, SyncBackend,
    SyncError, SyncState,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const TOKEN: &str = "ghp_test";
const KDF: KdfParams = KdfParams {
    m_kib: 8,
    t: 1,
    p: 1,
};
/// Files longer than this come back truncated, like GitHub's ~1 MB limit.
const TRUNCATE_AT: usize = 2000;

#[derive(Default)]
struct Fake {
    gists: BTreeMap<String, (BTreeMap<String, String>, Vec<String>)>,
    next: u32,
    requests: Vec<String>,
}

type Shared = Arc<Mutex<Fake>>;

fn gist_json(base: &str, id: &str, files: &BTreeMap<String, String>, history: &[String]) -> Value {
    let files: serde_json::Map<String, Value> = files
        .iter()
        .map(|(name, content)| {
            let truncated = content.len() > TRUNCATE_AT;
            let shown = if truncated {
                &content[..TRUNCATE_AT]
            } else {
                content
            };
            (
                name.clone(),
                json!({ "filename": name, "content": shown, "truncated": truncated,
                        "raw_url": format!("{base}/raw/{id}/{name}") }),
            )
        })
        .collect();
    let history: Vec<Value> = history
        .iter()
        .rev()
        .map(|v| json!({ "version": v }))
        .collect();
    json!({ "id": id, "updated_at": format!("2026-12-12T00:00:{:02}Z", history.len()),
            "files": files, "history": history })
}

fn handle(
    fake: &Shared,
    base: &str,
    method: &str,
    path: &str,
    auth: Option<&str>,
    body: &str,
) -> (u16, String) {
    let mut f = fake.lock().unwrap();
    f.requests.push(format!("{method} {path}"));
    if auth != Some(&format!("Bearer {TOKEN}")) {
        return (401, json!({"message": "Bad credentials"}).to_string());
    }
    let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let segments: Vec<&str> = path
        .split('?')
        .next()
        .unwrap()
        .trim_matches('/')
        .split('/')
        .collect();
    match (method, segments.as_slice()) {
        ("GET", ["user"]) => (200, json!({"login": "tester"}).to_string()),
        ("GET", ["gists"]) => {
            let list: Vec<Value> = f
                .gists
                .iter()
                .map(|(id, (files, h))| gist_json(base, id, files, h))
                .collect();
            (200, Value::Array(list).to_string())
        }
        ("POST", ["gists"]) => {
            assert_eq!(body["public"], json!(false), "sync gists must be secret");
            f.next += 1;
            let id = format!("g{}", f.next);
            let files = body["files"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v["content"].as_str().unwrap().to_owned()))
                .collect();
            f.gists.insert(id.clone(), (files, vec!["v1".into()]));
            let (files, h) = &f.gists[&id];
            (201, gist_json(base, &id, files, h).to_string())
        }
        ("GET", ["gists", id]) => match f.gists.get(*id) {
            Some((files, h)) => (200, gist_json(base, id, files, h).to_string()),
            None => (404, json!({"message": "Not Found"}).to_string()),
        },
        ("PATCH", ["gists", id]) => {
            let Some((files, h)) = f.gists.get_mut(*id) else {
                return (404, "{}".into());
            };
            for (name, v) in body["files"].as_object().unwrap() {
                files.insert(name.clone(), v["content"].as_str().unwrap().to_owned());
            }
            h.push(format!("v{}", h.len() + 1));
            (200, gist_json(base, id, files, h).to_string())
        }
        ("DELETE", ["gists", id]) => {
            f.gists.remove(*id);
            (204, String::new())
        }
        ("GET", ["raw", id, name]) => (200, f.gists[*id].0[*name].clone()),
        _ => (404, "{}".into()),
    }
}

async fn serve() -> (String, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let fake: Shared = Arc::default();
    let (f, b) = (fake.clone(), base.clone());
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let (f, b) = (f.clone(), b.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                let head_end = loop {
                    let n = sock.read(&mut chunk).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let header = |name: &str| {
                    head.lines()
                        .find(|l| l.to_ascii_lowercase().starts_with(&format!("{name}:")))
                        .map(|l| l.split_once(':').unwrap().1.trim().to_owned())
                };
                let len: usize = header("content-length").map_or(0, |v| v.parse().unwrap());
                while buf.len() < head_end + len {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                }
                let mut first = head.lines().next().unwrap().split(' ');
                let (method, path) = (first.next().unwrap(), first.next().unwrap());
                if path.starts_with("/gists") || path == "/user" {
                    assert_eq!(
                        header("x-github-api-version").as_deref(),
                        Some("2022-11-28")
                    );
                }
                let body = String::from_utf8_lossy(&buf[head_end..head_end + len]).to_string();
                let auth = header("authorization");
                let (status, out) = handle(&f, &b, method, path, auth.as_deref(), &body);
                let resp = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
                    out.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (base, fake)
}

#[derive(Default)]
struct Device(Mutex<BTreeMap<String, Value>>);

impl LocalData for Device {
    fn snapshot(&self, _: &BTreeSet<String>) -> termex_sync::Result<Snapshot> {
        Ok(Snapshot {
            values: self.0.lock().unwrap().clone(),
            secrets_readable: true,
        })
    }
    fn apply(&self, changes: &BTreeMap<String, Change>) -> termex_sync::Result<()> {
        let mut v = self.0.lock().unwrap();
        for (k, c) in changes {
            match c {
                Change::Set(x) => v.insert(k.clone(), x.clone()),
                Change::Delete => v.remove(k),
            };
        }
        Ok(())
    }
}

async fn sync_device(
    backend: &GistBackend,
    device: &Device,
    state: &mut SyncState,
    crypto: &Crypto,
    hasher: &Hasher,
    name: &str,
    now: i64,
) -> termex_sync::Result<termex_sync::Report> {
    termex_sync::sync(
        backend,
        device,
        state,
        &Round {
            crypto,
            hasher,
            device: name,
            include_secrets: true,
            now,
        },
    )
    .await
}

#[tokio::test]
async fn setup_join_sync_and_delete_through_the_api() {
    let (base, fake) = serve().await;

    // Bad token.
    let bad = GitHub::with_api("nope", &base).unwrap();
    assert!(matches!(bad.login().await, Err(SyncError::Auth)));

    // Mac A: set up.
    let gh = GitHub::with_api(TOKEN, &base).unwrap();
    assert_eq!(gh.login().await.unwrap(), "tester");
    assert!(gh.find().await.unwrap().is_empty());
    let crypto_a = Crypto::create("correct horse", KDF).unwrap();
    let id = gh.create(&crypto_a.meta.to_json(), None).await.unwrap();
    let a_backend = GistBackend {
        github: gh.clone(),
        id: id.clone(),
    };
    let a = Device::default();
    // Big enough to be truncated by the API (read back through raw_url).
    let long_name = "x".repeat(3000);
    a.0.lock().unwrap().insert(
        "profile:1".into(),
        json!({"name": long_name, "host": "db.internal"}),
    );
    let mut a_state = SyncState::default();
    let ha = Hasher::new(b"a");
    sync_device(&a_backend, &a, &mut a_state, &crypto_a, &ha, "Mac A", 1000)
        .await
        .unwrap();

    // Nothing readable in the gist.
    {
        let f = fake.lock().unwrap();
        for content in f.gists[&id].0.values() {
            assert!(!content.contains("db.internal") && !content.contains("xxxxxxxx"));
        }
    }

    // Mac B: finds the gist, joins with the passphrase, gets the profile.
    let found = gh.find().await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, id);
    let b_backend = GistBackend {
        github: gh.clone(),
        id: id.clone(),
    };
    let remote = b_backend.fetch().await.unwrap();
    let meta = Meta::parse(&remote.meta).unwrap();
    assert!(matches!(
        Crypto::derive("wrong", meta.clone())
            .unwrap()
            .open(remote.data.as_deref().unwrap()),
        Err(SyncError::WrongPassphrase)
    ));
    let crypto_b = Crypto::derive("correct horse", meta).unwrap();
    let b = Device::default();
    let mut b_state = SyncState::default();
    let hb = Hasher::new(b"b");
    sync_device(&b_backend, &b, &mut b_state, &crypto_b, &hb, "Mac B", 2000)
        .await
        .unwrap();
    assert_eq!(b.0.lock().unwrap()["profile:1"]["host"], "db.internal");

    // B edits; A receives it.
    b.0.lock()
        .unwrap()
        .insert("settings:terminal".into(), json!({"font_size": 16}));
    let r = sync_device(&b_backend, &b, &mut b_state, &crypto_b, &hb, "Mac B", 3000)
        .await
        .unwrap();
    assert_eq!(r.sent, 1);
    let r = sync_device(&a_backend, &a, &mut a_state, &crypto_a, &ha, "Mac A", 4000)
        .await
        .unwrap();
    assert_eq!(r.received, 1);
    assert_eq!(
        a.0.lock().unwrap()["settings:terminal"],
        json!({"font_size": 16})
    );

    // A stale push (another revision landed after our fetch) is refused, not overwriting.
    let stale = a_backend.push("data", "v1").await.unwrap();
    assert_eq!(stale, termex_sync::PushOutcome::Stale);

    // Every request was authenticated and stayed on the gist endpoints.
    for r in &fake.lock().unwrap().requests {
        assert!(
            r.starts_with("GET /user") || r.contains(" /gists") || r.starts_with("GET /raw/"),
            "{r}"
        );
    }

    // Deleting the gist; afterwards it's reported missing.
    gh.delete(&id).await.unwrap();
    assert!(matches!(
        a_backend.fetch().await,
        Err(SyncError::GistMissing)
    ));
    gh.delete(&id).await.unwrap(); // already gone: fine
}
