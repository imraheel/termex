//! Reading `~/.ssh/config` for import: every concrete `Host` alias (also from `Include`d files),
//! with the values ssh would use for it (wildcard sections such as `Host *` applied).

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::target::{is_concrete, try_load_config};

/// One host from the config, with only what the config sets (no defaults filled in).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConfigHost {
    /// The `Host` alias.
    pub alias: String,
    /// `HostName`, or the alias when not set.
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    /// First `IdentityFile`, with the home directory written as `~`.
    pub identity_file: Option<String>,
    /// `ServerAliveInterval`, seconds.
    pub keepalive: Option<u32>,
    /// `ProxyJump` hops as written (aliases or `user@host:port`); empty for `none`.
    pub jump: Vec<String>,
    /// Things that won't carry over, shown in the import preview.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ConfigScan {
    pub hosts: Vec<ConfigHost>,
    /// Patterns (`Host *.prod`, `Host *`) that were applied but aren't hosts themselves.
    pub patterns: Vec<String>,
}

fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Read `path` (normally `~/.ssh/config`). A missing file is an empty result.
pub fn scan_config(path: &Path) -> Result<ConfigScan, String> {
    let Some(config) = try_load_config(path)? else {
        return Ok(ConfigScan::default());
    };
    let home: Option<PathBuf> = path
        .parent()
        .filter(|d| d.file_name().is_some_and(|n| n == ".ssh"))
        .and_then(Path::parent)
        .map(Path::to_owned)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from));

    let mut scan = ConfigScan::default();
    for block in config.get_hosts() {
        if block.criteria.is_some() {
            continue; // `Match` blocks apply conditionally; nothing to import from them
        }
        for clause in &block.pattern {
            if is_concrete(clause) {
                if scan.hosts.iter().any(|h| h.alias == clause.pattern) {
                    continue;
                }
                let p = config.query(&clause.pattern);
                let mut notes = Vec::new();
                let jump = p
                    .proxy_jump
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .flat_map(|j| {
                        j.split(',')
                            .map(|s| s.trim().to_owned())
                            .collect::<Vec<_>>()
                    })
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
                    .collect::<Vec<_>>();
                if p.proxy_command.is_some() && jump.is_empty() {
                    notes.push("Uses ProxyCommand, which Termex doesn't support yet.".into());
                }
                if p.identity_file.as_ref().is_some_and(|f| f.len() > 1) {
                    notes.push("Has several IdentityFile lines; only the first is kept.".into());
                }
                if !p.local_forward.is_empty()
                    || !p.remote_forward.is_empty()
                    || !p.dynamic_forward.is_empty()
                {
                    notes.push("Port forwarding isn't imported (not supported yet).".into());
                }
                scan.hosts.push(ConfigHost {
                    alias: clause.pattern.clone(),
                    host: p
                        .host_name
                        .clone()
                        .unwrap_or_else(|| clause.pattern.clone()),
                    port: p.port,
                    user: p.user.clone(),
                    identity_file: p
                        .identity_file
                        .as_ref()
                        .and_then(|f| f.first())
                        .map(|f| tilde(f, home.as_deref())),
                    keepalive: p
                        .server_alive_interval
                        .map(|d| d.as_secs() as u32)
                        .filter(|s| *s > 0),
                    jump,
                    notes,
                });
            } else {
                let text = clause.to_string();
                if !scan.patterns.contains(&text) {
                    scan.patterns.push(text);
                }
            }
        }
    }
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home_with(config: &str, extra: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let ssh = home.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("config"), config).unwrap();
        for (name, text) in extra {
            let p = ssh.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let path = ssh.join("config");
        (home, path)
    }

    fn find<'a>(scan: &'a ConfigScan, alias: &str) -> &'a ConfigHost {
        scan.hosts
            .iter()
            .find(|h| h.alias == alias)
            .unwrap_or_else(|| panic!("{alias} not found in {scan:?}"))
    }

    #[test]
    fn real_world_config() {
        let (home, path) = home_with(
            "\
Include config.d/*
Include ~/.ssh/extra

Host web web-alias
    HostName 10.0.0.5
    User deploy
    IdentityFile ~/.ssh/id_web

Host db
    HostName db.internal
    Port 2222
    ProxyJump bastion

Host *.prod !skip.prod
    User produser
    ServerAliveInterval 30

Host api.prod

Host bastion
    HostName bastion.example.com

Host *
    IdentityFile ~/.ssh/id_default
",
            &[
                (
                    "config.d/team",
                    "Host team-box\n  HostName 192.168.1.9\n  User team\n",
                ),
                ("extra", "Host extra-host\n  HostName extra.example.com\n"),
            ],
        );
        let scan = scan_config(&path).unwrap();
        let aliases: Vec<_> = scan.hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(
            aliases,
            [
                "team-box",
                "extra-host",
                "web",
                "web-alias",
                "db",
                "api.prod",
                "bastion"
            ]
        );

        let web = find(&scan, "web");
        assert_eq!(web.host, "10.0.0.5");
        assert_eq!(web.user.as_deref(), Some("deploy"));
        assert_eq!(web.identity_file.as_deref(), Some("~/.ssh/id_web"));
        assert_eq!(find(&scan, "web-alias").host, "10.0.0.5");

        let db = find(&scan, "db");
        assert_eq!((db.host.as_str(), db.port), ("db.internal", Some(2222)));
        assert_eq!(db.jump, ["bastion"]);
        // `Host *` applies to hosts that don't set their own key.
        assert_eq!(db.identity_file.as_deref(), Some("~/.ssh/id_default"));

        // Wildcard sections apply.
        let api = find(&scan, "api.prod");
        assert_eq!(api.host, "api.prod");
        assert_eq!(api.user.as_deref(), Some("produser"));
        assert_eq!(api.keepalive, Some(30));

        assert_eq!(find(&scan, "team-box").user.as_deref(), Some("team"));
        assert_eq!(find(&scan, "extra-host").host, "extra.example.com");
        assert!(scan.patterns.contains(&"*.prod".to_string()));
        assert!(scan.patterns.contains(&"!skip.prod".to_string()));
        assert!(scan.patterns.contains(&"*".to_string()));
        drop(home);
    }

    #[test]
    fn notes_for_what_does_not_carry_over() {
        let (_home, path) = home_with(
            "\
Host legacy
    HostName old.example.com
    ProxyCommand nc -X 5 -x proxy:1080 %h %p
    LocalForward 8080 localhost:80
    IdentityFile ~/.ssh/a
    IdentityFile ~/.ssh/b

Host direct
    ProxyJump none
",
            &[],
        );
        let scan = scan_config(&path).unwrap();
        let legacy = find(&scan, "legacy");
        assert_eq!(legacy.notes.len(), 3, "{:?}", legacy.notes);
        assert!(find(&scan, "direct").jump.is_empty());
    }

    #[test]
    fn missing_and_broken_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            scan_config(&dir.path().join("nope"))
                .unwrap()
                .hosts
                .is_empty()
        );
        // An Include loop is reported, not followed forever.
        let (_home, path) = home_with("Include config\nHost a\n", &[]);
        assert!(scan_config(&path).is_err());
    }
}
