//! What to connect to: parse what the user typed, then fill in the rest from `~/.ssh/config`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A connection target as entered by the user or built from a saved profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshTarget {
    /// Hostname, IP address, or an alias from `~/.ssh/config`.
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    /// Jump hosts, connected in order (like `ssh -J a,b`). `None` uses `ProxyJump` from
    /// `~/.ssh/config`; an empty list connects directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump: Option<Vec<SshTarget>>,
    /// Which login methods to try.
    #[serde(default, skip_serializing_if = "AuthMethod::is_auto")]
    pub auth: AuthMethod,
    /// Seconds between keepalives (overrides ssh config and the default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keepalive: Option<u32>,
}

/// Login methods to try. `Auto` tries everything the server offers, in OpenSSH's order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    #[default]
    Auto,
    /// Keys held by the SSH agent.
    Agent,
    /// Key files (the profile's, ssh config's, or the default ones).
    PublicKey,
    Password,
    KeyboardInteractive,
}

impl AuthMethod {
    pub fn is_auto(&self) -> bool {
        *self == AuthMethod::Auto
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("enter a host, e.g. user@example.com")]
    Empty,
    #[error("invalid port '{0}'")]
    BadPort(String),
    #[error("option {0} needs a value")]
    MissingValue(String),
    #[error("unsupported option {0}")]
    Unsupported(String),
    #[error("unexpected '{0}'")]
    Unexpected(String),
}

impl SshTarget {
    /// Accepts `host`, `user@host`, `user@host:port`, `[v6addr]:port`, or an ssh command line
    /// such as `ssh -p 2222 -i ~/.ssh/key -J bastion user@host`.
    pub fn parse(input: &str) -> Result<Self, ParseError> {
        let mut words = input.split_whitespace().peekable();
        if words.peek() == Some(&"ssh") {
            words.next();
        }
        let (mut port, mut user, mut identity, mut dest) = (None, None, None, None::<String>);
        let mut jump = None;
        while let Some(w) = words.next() {
            let mut value = |flag: &str| {
                words
                    .next()
                    .map(str::to_owned)
                    .ok_or_else(|| ParseError::MissingValue(flag.into()))
            };
            match w {
                "-p" => port = Some(parse_port(&value("-p")?)?),
                "-l" => user = Some(value("-l")?),
                "-i" => identity = Some(value("-i")?),
                "-J" => jump = Some(parse_jump_list(&value("-J")?)?),
                f if f.starts_with('-') => return Err(ParseError::Unsupported(f.into())),
                d if dest.is_none() => dest = Some(d.into()),
                other => return Err(ParseError::Unexpected(other.into())),
            }
        }
        let dest = dest.ok_or(ParseError::Empty)?;
        let (dest_user, hostport) = match dest.rsplit_once('@') {
            Some((u, h)) if !u.is_empty() => (Some(u.to_owned()), h),
            Some((_, h)) => (None, h),
            None => (None, dest.as_str()),
        };
        let (host, dest_port) = split_host_port(hostport)?;
        if host.is_empty() {
            return Err(ParseError::Empty);
        }
        Ok(SshTarget {
            host,
            // Explicit flags win over the user@host:port form, like ssh.
            port: port.or(dest_port),
            user: user.or(dest_user),
            identity_file: identity,
            jump,
            ..Default::default()
        })
    }

    /// `user@host:port`-style short form, for status lines and titles.
    pub fn label(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let user = self
            .user
            .as_deref()
            .map(|u| format!("{u}@"))
            .unwrap_or_default();
        match self.port {
            Some(p) => format!("{user}{host}:{p}"),
            None => format!("{user}{}", self.host),
        }
    }
}

/// `a,user@b:2222` (ProxyJump / `-J` syntax). `none` means no jump hosts.
pub fn parse_jump_list(s: &str) -> Result<Vec<SshTarget>, ParseError> {
    if s.trim().eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    s.split(',')
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(|h| {
            // ProxyJump also allows ssh://user@host:port.
            SshTarget::parse(h.strip_prefix("ssh://").unwrap_or(h))
        })
        .collect()
}

fn parse_port(s: &str) -> Result<u16, ParseError> {
    s.parse::<u16>()
        .ok()
        .filter(|p| *p > 0)
        .ok_or_else(|| ParseError::BadPort(s.into()))
}

fn split_host_port(s: &str) -> Result<(String, Option<u16>), ParseError> {
    if let Some(rest) = s.strip_prefix('[') {
        // [2001:db8::1]:2222
        let (host, after) = rest
            .split_once(']')
            .ok_or_else(|| ParseError::Unexpected(s.into()))?;
        let port = match after.strip_prefix(':') {
            Some(p) => Some(parse_port(p)?),
            None if after.is_empty() => None,
            None => return Err(ParseError::Unexpected(after.into())),
        };
        return Ok((host.into(), port));
    }
    match s.split_once(':') {
        // Exactly one colon: host:port. More than one: a bare IPv6 address.
        Some((h, p)) if !p.contains(':') => Ok((h.into(), Some(parse_port(p)?))),
        _ => Ok((s.into(), None)),
    }
}

/// A target with everything filled in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Resolved {
    /// What the user typed (alias or host); used for display.
    pub alias: String,
    /// Address to connect to (`HostName` from ssh config, or the alias itself).
    pub host: String,
    pub port: u16,
    pub user: String,
    pub identity_files: Vec<PathBuf>,
    /// `IdentitiesOnly yes`: don't offer agent keys other than the listed files.
    pub identities_only: bool,
    #[serde(skip)]
    pub keepalive: Option<Duration>,
    /// Jump hosts to go through, in order (each resolved like a normal target).
    pub jump: Vec<Resolved>,
    pub auth: AuthMethod,
    /// Whether any value came from `~/.ssh/config`.
    pub from_config: bool,
}

impl Resolved {
    pub fn label(&self) -> String {
        format!("{}@{}", self.user, self.alias)
    }

    /// Identifies the connection (for sharing jump host connections between sessions).
    pub fn key(&self) -> String {
        let ids: Vec<_> = self
            .identity_files
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        format!(
            "{}@{}:{} [{}] {:?}",
            self.user,
            self.host,
            self.port,
            ids.join(","),
            self.auth
        )
    }
}

fn expand_tilde(p: &Path, home: Option<&Path>) -> PathBuf {
    match (p.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => p.to_owned(),
    }
}

/// Resolve `target` using `ssh_config` (if it exists), falling back to defaults: port 22,
/// the local user name, and `default_identities`.
pub fn resolve(
    target: &SshTarget,
    ssh_config: Option<&Path>,
    default_identities: &[PathBuf],
) -> Resolved {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let params = ssh_config
        .and_then(load_config)
        .map(|c| ConfigValues::from(c.query(&target.host)))
        .unwrap_or_default();
    let from_config = params.host_name.is_some()
        || params.user.is_some()
        || params.port.is_some()
        || params.identity_file.is_some();

    let mut identity_files: Vec<PathBuf> = Vec::new();
    if let Some(explicit) = &target.identity_file {
        identity_files.push(expand_tilde(Path::new(explicit), home.as_deref()));
    }
    if let Some(files) = &params.identity_file {
        identity_files.extend(files.iter().map(|f| expand_tilde(f, home.as_deref())));
    }
    if identity_files.is_empty() {
        identity_files = default_identities.to_vec();
    }

    Resolved {
        alias: target.host.clone(),
        host: params
            .host_name
            .clone()
            .unwrap_or_else(|| target.host.clone()),
        port: target.port.or(params.port).unwrap_or(22),
        user: target
            .user
            .clone()
            .or(params.user.clone())
            .or_else(|| std::env::var("USER").ok())
            .unwrap_or_else(|| "root".into()),
        identity_files,
        identities_only: params.identities_only.unwrap_or(false),
        keepalive: target
            .keepalive
            .map(|s| Duration::from_secs(s.into()))
            .or(params.server_alive_interval)
            .filter(|d| !d.is_zero()),
        jump: resolve_jumps(
            target,
            params.proxy_jump.as_deref(),
            ssh_config,
            default_identities,
        ),
        auth: target.auth,
        from_config,
    }
}

const MAX_JUMPS: usize = 8;

fn resolve_jumps(
    target: &SshTarget,
    proxy_jump: Option<&[String]>,
    ssh_config: Option<&Path>,
    default_identities: &[PathBuf],
) -> Vec<Resolved> {
    let hops = match &target.jump {
        Some(explicit) => explicit.clone(),
        None => match proxy_jump {
            Some(list) => match parse_jump_list(&list.join(",")) {
                Ok(hops) => hops,
                Err(e) => {
                    tracing::warn!(error = %e, "ignoring unparseable ProxyJump");
                    Vec::new()
                }
            },
            None => Vec::new(),
        },
    };
    hops.iter()
        .take(MAX_JUMPS)
        .map(|hop| {
            // A hop's own ProxyJump isn't followed: the chain is exactly what was asked for.
            let hop = SshTarget {
                jump: Some(Vec::new()),
                ..hop.clone()
            };
            resolve(&hop, ssh_config, default_identities)
        })
        .collect()
}

/// The ssh config values we use (copied out of `ssh2_config::HostParams`).
#[derive(Default)]
struct ConfigValues {
    host_name: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<Vec<PathBuf>>,
    identities_only: Option<bool>,
    server_alive_interval: Option<Duration>,
    proxy_jump: Option<Vec<String>>,
}

impl From<ssh2_config::HostParams> for ConfigValues {
    fn from(p: ssh2_config::HostParams) -> Self {
        Self {
            host_name: p.host_name,
            user: p.user,
            port: p.port,
            identity_file: p.identity_file,
            identities_only: p.identities_only,
            server_alive_interval: p.server_alive_interval,
            proxy_jump: p.proxy_jump,
        }
    }
}

/// The home directory a config file belongs to: `<home>/.ssh/config` → `<home>`. `~` and
/// relative `Include` paths are resolved against it.
fn config_home(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    if dir.file_name().is_some_and(|n| n == ".ssh") {
        return dir.parent().map(Path::to_owned);
    }
    std::env::var_os("HOME").map(PathBuf::from)
}

pub(crate) fn load_config(path: &Path) -> Option<ssh2_config::SshConfig> {
    try_load_config(path)
        .map_err(|e| tracing::warn!(path = %path.display(), error = %e, "ignoring unreadable ssh config"))
        .ok()
        .flatten()
}

/// `Ok(None)` when there is no config file.
pub(crate) fn try_load_config(path: &Path) -> Result<Option<ssh2_config::SshConfig>, String> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut reader = std::io::BufReader::new(file);
    let mut config = ssh2_config::SshConfig::default();
    if let Some(home) = config_home(path) {
        config = config.home_dir(home);
    }
    config
        .parse(&mut reader, ssh2_config::ParseRule::ALLOW_UNKNOWN_FIELDS)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Whether a `Host` pattern names one host (no wildcards, not negated).
pub(crate) fn is_concrete(pattern: &ssh2_config::HostClause) -> bool {
    !pattern.negated && !pattern.pattern.is_empty() && !pattern.pattern.contains(['*', '?'])
}

/// Concrete host aliases from an ssh config (`Host` lines without wildcards or negation, in
/// included files too), for suggestions in the connect dialog.
pub fn config_hosts(path: &Path) -> Vec<String> {
    let Some(config) = load_config(path) else {
        return Vec::new();
    };
    let mut hosts: Vec<String> = Vec::new();
    for host in config.get_hosts().iter().filter(|h| h.criteria.is_none()) {
        for clause in host.pattern.iter().filter(|c| is_concrete(c)) {
            if !hosts.contains(&clause.pattern) {
                hosts.push(clause.pattern.clone());
            }
        }
    }
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(host: &str, port: Option<u16>, user: Option<&str>) -> SshTarget {
        SshTarget {
            host: host.into(),
            port,
            user: user.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn parses_common_forms() {
        assert_eq!(
            SshTarget::parse("example.com").unwrap(),
            t("example.com", None, None)
        );
        assert_eq!(
            SshTarget::parse("me@example.com").unwrap(),
            t("example.com", None, Some("me"))
        );
        assert_eq!(
            SshTarget::parse(" me@example.com:2222 ").unwrap(),
            t("example.com", Some(2222), Some("me"))
        );
        assert_eq!(
            SshTarget::parse("me@[::1]:2200").unwrap(),
            t("::1", Some(2200), Some("me"))
        );
        assert_eq!(
            SshTarget::parse("fe80::1").unwrap(),
            t("fe80::1", None, None)
        );
        assert_eq!(
            SshTarget::parse("ssh -p 2022 -l root -i ~/.ssh/k web-01").unwrap(),
            SshTarget {
                identity_file: Some("~/.ssh/k".into()),
                ..t("web-01", Some(2022), Some("root"))
            }
        );
        // Email-like users: the last @ separates user and host.
        assert_eq!(
            SshTarget::parse("a@b.com@host").unwrap(),
            t("host", None, Some("a@b.com"))
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(SshTarget::parse("   "), Err(ParseError::Empty));
        assert_eq!(SshTarget::parse("me@"), Err(ParseError::Empty));
        assert_eq!(
            SshTarget::parse("host:99999"),
            Err(ParseError::BadPort("99999".into()))
        );
        assert_eq!(
            SshTarget::parse("ssh -p"),
            Err(ParseError::MissingValue("-p".into()))
        );
        assert_eq!(
            SshTarget::parse("ssh -X host"),
            Err(ParseError::Unsupported("-X".into()))
        );
        assert_eq!(
            SshTarget::parse("a b"),
            Err(ParseError::Unexpected("b".into()))
        );
    }

    #[test]
    fn resolves_from_ssh_config() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("config");
        std::fs::write(
            &cfg,
            "Host web\n  HostName 10.0.0.5\n  User deploy\n  Port 2200\n  IdentityFile /keys/web\n  ProxyJump bastion,ops@gw:2022\n  ServerAliveInterval 20\n\nHost bastion\n  HostName 203.0.113.9\n  User jump\n  ProxyJump elsewhere\n\nHost *\n  IdentitiesOnly yes\n  SomeFutureOption on\n",
        )
        .unwrap();
        let r = resolve(
            &t("web", None, None),
            Some(&cfg),
            &[PathBuf::from("/default")],
        );
        assert_eq!(r.host, "10.0.0.5");
        assert_eq!(r.user, "deploy");
        assert_eq!(r.port, 2200);
        assert_eq!(r.identity_files, vec![PathBuf::from("/keys/web")]);
        assert!(r.identities_only);
        // ProxyJump hops are resolved through the config too (but not their own ProxyJump).
        let hops: Vec<_> = r
            .jump
            .iter()
            .map(|h| (h.label(), h.host.as_str(), h.port))
            .collect();
        assert_eq!(
            hops,
            [
                ("jump@bastion".to_string(), "203.0.113.9", 22),
                ("ops@gw".to_string(), "gw", 2022)
            ]
        );
        assert!(r.jump.iter().all(|h| h.jump.is_empty()));
        assert_eq!(r.keepalive, Some(Duration::from_secs(20)));
        assert!(r.from_config);
        assert_eq!(r.label(), "deploy@web");

        // Values typed by the user win over the config, including "no jump hosts".
        let typed = SshTarget {
            jump: Some(Vec::new()),
            keepalive: Some(5),
            ..t("web", Some(22), Some("root"))
        };
        let r = resolve(&typed, Some(&cfg), &[]);
        assert_eq!((r.port, r.user.as_str()), (22, "root"));
        assert!(r.jump.is_empty());
        assert_eq!(r.keepalive, Some(Duration::from_secs(5)));
    }

    #[test]
    fn parses_jump_hosts() {
        let target = SshTarget::parse("ssh -J bastion,ops@gw:2022 me@web").unwrap();
        assert_eq!(
            target.jump,
            Some(vec![
                t("bastion", None, None),
                t("gw", Some(2022), Some("ops"))
            ])
        );
        assert_eq!(parse_jump_list("none").unwrap(), vec![]);
        assert_eq!(
            parse_jump_list("ssh://a@b:1").unwrap(),
            vec![t("b", Some(1), Some("a"))]
        );
        assert!(parse_jump_list("a,b:0").is_err());
        assert_eq!(t("::1", Some(2), Some("u")).label(), "u@[::1]:2");
        assert_eq!(t("web", None, None).label(), "web");
    }

    #[test]
    fn lists_config_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("config");
        std::fs::write(&cfg, "# c\nHost web db \"api\"\n  HostName x\nhost=bastion\nHost *.internal !skip\nMatch all\nHost web\n").unwrap();
        assert_eq!(config_hosts(&cfg), ["web", "db", "api", "bastion"]);
        assert!(config_hosts(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn defaults_without_config() {
        let r = resolve(
            &t("example.com", None, Some("me")),
            None,
            &[PathBuf::from("/id")],
        );
        assert_eq!(r.host, "example.com");
        assert_eq!(r.port, 22);
        assert_eq!(r.identity_files, vec![PathBuf::from("/id")]);
        assert!(!r.from_config);
        assert!(r.jump.is_empty());
    }
}
