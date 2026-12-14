//! GitHub Gist backend: one secret gist holding the two files from [`crate::envelope`].
//!
//! A secret gist is only unlisted (anyone with its URL can read it), which is why everything
//! in it is encrypted. The token needs only the `gist` scope (classic) or the "Gists: read and
//! write" permission (fine-grained).

use std::time::Duration;

use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde_json::json;

use crate::engine::{PushOutcome, RemoteFiles, SyncBackend};
use crate::envelope::{DATA_FILE, META_FILE};
use crate::{Result, SyncError};

pub const API: &str = "https://api.github.com";
const DESCRIPTION: &str = "Termex sync (end-to-end encrypted; do not edit)";

#[derive(Clone)]
pub struct GitHub {
    http: reqwest::Client,
    api: String,
    token: String,
}

#[derive(Deserialize)]
struct GistFile {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    raw_url: Option<String>,
}

#[derive(Deserialize)]
struct Revision {
    version: String,
}

#[derive(Deserialize)]
struct Gist {
    id: String,
    #[serde(default)]
    updated_at: String,
    files: std::collections::BTreeMap<String, Option<GistFile>>,
    #[serde(default)]
    history: Vec<Revision>,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

/// A sync gist found in the account.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Found {
    pub id: String,
    pub updated_at: String,
}

impl GitHub {
    pub fn new(token: &str) -> Result<Self> {
        Self::with_api(token, API)
    }

    pub fn with_api(token: &str, api: &str) -> Result<Self> {
        // reqwest is built without a bundled crypto provider (the updater does the same).
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            // Deprecated only for lacking post-quantum key exchange; ring keeps the app ~4 MB
            // smaller than aws-lc-rs, and is what russh and the updater use too.
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
        let http = reqwest::Client::builder()
            .user_agent(concat!("Termex/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let token = token.trim();
        if token.is_empty() {
            return Err(SyncError::Auth);
        }
        Ok(Self {
            http,
            api: api.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
        })
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
    }

    async fn send(&self, req: RequestBuilder) -> Result<Response> {
        let resp = req.send().await.map_err(network)?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let limited = resp
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|v| v == "0");
        let message = resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v.get("message")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| status.to_string());
        Err(match status {
            StatusCode::UNAUTHORIZED => SyncError::Auth,
            StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS if limited => {
                SyncError::GitHub("rate limit reached; sync will retry later".into())
            }
            StatusCode::FORBIDDEN => SyncError::Auth,
            StatusCode::NOT_FOUND => SyncError::GistMissing,
            _ => SyncError::GitHub(message),
        })
    }

    /// The account the token belongs to.
    pub async fn login(&self) -> Result<String> {
        let resp = self.send(self.request(Method::GET, "/user")).await?;
        let user: User = resp.json().await.map_err(network)?;
        Ok(user.login)
    }

    /// Termex sync gists in the account, most recently updated first.
    pub async fn find(&self) -> Result<Vec<Found>> {
        let mut found = Vec::new();
        for page in 1..=10 {
            let resp = self
                .send(self.request(Method::GET, &format!("/gists?per_page=100&page={page}")))
                .await
                // Fine-grained tokens without "Gists" access get 404 here, not 403.
                .map_err(|e| match e {
                    SyncError::GistMissing => SyncError::Auth,
                    e => e,
                })?;
            let gists: Vec<Gist> = resp.json().await.map_err(network)?;
            let n = gists.len();
            found.extend(
                gists
                    .into_iter()
                    .filter(|g| g.files.contains_key(META_FILE))
                    .map(|g| Found {
                        id: g.id,
                        updated_at: g.updated_at,
                    }),
            );
            if n < 100 {
                break;
            }
        }
        found.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(found)
    }

    /// Make the sync gist (secret), with the meta file and, if given, the first data.
    pub async fn create(&self, meta: &str, data: Option<&str>) -> Result<String> {
        let mut files = serde_json::Map::new();
        files.insert(META_FILE.into(), json!({ "content": meta }));
        // GitHub refuses empty files; a placeholder means "nothing synced yet".
        files.insert(
            DATA_FILE.into(),
            json!({ "content": data.unwrap_or(EMPTY_DATA) }),
        );
        let body = json!({ "description": DESCRIPTION, "public": false, "files": files });
        let resp = self
            .send(self.request(Method::POST, "/gists").json(&body))
            .await?;
        let gist: Gist = resp.json().await.map_err(network)?;
        Ok(gist.id)
    }

    /// Replace the meta file (new passphrase) and data together.
    pub async fn replace(&self, id: &str, meta: &str, data: &str) -> Result<String> {
        let body = json!({ "files": {
            META_FILE: { "content": meta },
            DATA_FILE: { "content": data },
        }});
        let gist = self.patch(id, &body).await?;
        Ok(version_of(&gist)?.to_owned())
    }

    /// Delete the sync gist (and with it, its revision history).
    pub async fn delete(&self, id: &str) -> Result<()> {
        match self
            .send(self.request(Method::DELETE, &format!("/gists/{}", path_segment(id)?)))
            .await
        {
            Ok(_) | Err(SyncError::GistMissing) => Ok(()),
            Err(e) => Err(e),
        }
    }

    async fn get(&self, id: &str) -> Result<Gist> {
        let resp = self
            .send(self.request(Method::GET, &format!("/gists/{}", path_segment(id)?)))
            .await?;
        resp.json().await.map_err(network)
    }

    async fn patch(&self, id: &str, body: &serde_json::Value) -> Result<Gist> {
        let resp = self
            .send(
                self.request(Method::PATCH, &format!("/gists/{}", path_segment(id)?))
                    .json(body),
            )
            .await?;
        resp.json().await.map_err(network)
    }

    async fn content(&self, file: &GistFile) -> Result<String> {
        match (&file.content, file.truncated, &file.raw_url) {
            // Over ~1 MB the API cuts the content off; the raw URL has all of it.
            (_, true, Some(url)) => {
                if !url.starts_with("https://gist.githubusercontent.com/")
                    && !url.starts_with(&self.api)
                {
                    return Err(SyncError::Corrupt("unexpected file location".into()));
                }
                let resp = self
                    .send(self.http.get(url).bearer_auth(&self.token))
                    .await?;
                resp.text().await.map_err(network)
            }
            (Some(c), false, _) => Ok(c.clone()),
            _ => Err(SyncError::Corrupt("missing file content".into())),
        }
    }
}

/// Placeholder content of the data file before the first push.
pub const EMPTY_DATA: &str = "-";

fn network(e: reqwest::Error) -> SyncError {
    let mut msg = e.to_string();
    if e.is_timeout() {
        msg = "timed out".into();
    } else if e.is_connect() {
        msg = "no connection".into();
    }
    SyncError::Network(msg)
}

fn version_of(gist: &Gist) -> Result<&str> {
    gist.history
        .first()
        .map(|r| r.version.as_str())
        .ok_or_else(|| SyncError::GitHub("gist has no revision history".into()))
}

/// Gist ids are hex; refuse anything that could change the request path.
fn path_segment(id: &str) -> Result<&str> {
    if !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(id)
    } else {
        Err(SyncError::Local("invalid gist id".into()))
    }
}

/// The sync gist `id`, as a [`SyncBackend`].
pub struct GistBackend {
    pub github: GitHub,
    pub id: String,
}

impl SyncBackend for GistBackend {
    async fn fetch(&self) -> Result<RemoteFiles> {
        let gist = self.github.get(&self.id).await?;
        let meta = match gist.files.get(META_FILE) {
            Some(Some(f)) => self.github.content(f).await?,
            _ => return Err(SyncError::Corrupt("not a Termex sync gist".into())),
        };
        let data = match gist.files.get(DATA_FILE) {
            Some(Some(f)) => Some(self.github.content(f).await?).filter(|d| d.trim() != EMPTY_DATA),
            _ => None,
        };
        Ok(RemoteFiles {
            meta,
            data,
            version: version_of(&gist)?.to_owned(),
        })
    }

    async fn push(&self, data: &str, expected_version: &str) -> Result<PushOutcome> {
        // The Gist API has no conditional update; check right before writing, which leaves
        // only a sub-second window for two devices to overwrite each other.
        let current = self.github.get(&self.id).await?;
        if version_of(&current)? != expected_version {
            return Ok(PushOutcome::Stale);
        }
        let body = json!({ "files": { DATA_FILE: { "content": data } } });
        let gist = self.github.patch(&self.id, &body).await?;
        Ok(PushOutcome::Pushed {
            version: version_of(&gist)?.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gist_responses() {
        let g: Gist = serde_json::from_str(
            r#"{"id":"abc123","updated_at":"2026-12-12T10:00:00Z","description":"x",
                "files":{"termex.meta.json":{"filename":"termex.meta.json","content":"{}","truncated":false,"raw_url":"https://gist.githubusercontent.com/u/abc/raw/1/m"},
                         "termex.sync.txt":{"content":"QUJD","truncated":true,"raw_url":"https://gist.githubusercontent.com/u/abc/raw/1/d"}},
                "history":[{"version":"v2","committed_at":"…"},{"version":"v1"}]}"#,
        )
        .unwrap();
        assert_eq!(version_of(&g).unwrap(), "v2");
        assert!(g.files[DATA_FILE].as_ref().unwrap().truncated);
        // The list endpoint has no content or history.
        let list: Vec<Gist> = serde_json::from_str(
            r#"[{"id":"a","updated_at":"2026","files":{"termex.meta.json":{"filename":"termex.meta.json","raw_url":"x"}}},
                {"id":"b","updated_at":"2026","files":{"notes.md":{}}}]"#,
        )
        .unwrap();
        assert!(list[0].files.contains_key(META_FILE) && !list[1].files.contains_key(META_FILE));
    }

    #[test]
    fn gist_ids_cannot_escape_the_path() {
        assert!(path_segment("0123abcdef").is_ok());
        for bad in ["", "../user", "a/b", "a?x=1", "a b"] {
            assert!(path_segment(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn empty_token_is_refused() {
        assert!(matches!(GitHub::new("  "), Err(SyncError::Auth)));
    }
}
