//! Saved connection profiles (`profiles.toml`): load, validate, save, and turn a profile into
//! an SSH target (resolving jump hosts that are other profiles).

use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use tauri::State;
use termex_config::{Paths, Profile, ProfileAuth, ProfilesFile};
use termex_ssh::{AuthMethod, SshOptions, SshTarget};

use crate::commands::{CmdResult, CommandError};
use termex_secrets::SecretStore;

use crate::ssh::{Secrets, blocking, password_key_for};

pub struct ProfileStore {
    paths: Option<Paths>,
    file: RwLock<ProfilesFile>,
    warning: Mutex<Option<String>>,
}

impl ProfileStore {
    pub fn load() -> Self {
        let paths = Paths::resolve();
        let (file, warning) = match &paths {
            Some(p) => {
                let loaded = ProfilesFile::load(&p.profiles());
                (loaded.profiles, loaded.warning)
            }
            None => (ProfilesFile::default(), None),
        };
        Self {
            paths,
            file: RwLock::new(file),
            warning: Mutex::new(warning),
        }
    }
}

fn auth(a: ProfileAuth) -> AuthMethod {
    match a {
        ProfileAuth::Auto => AuthMethod::Auto,
        ProfileAuth::Agent => AuthMethod::Agent,
        ProfileAuth::PublicKey => AuthMethod::PublicKey,
        ProfileAuth::Password => AuthMethod::Password,
        ProfileAuth::KeyboardInteractive => AuthMethod::KeyboardInteractive,
    }
}

/// The profile's own connection settings, without jump hosts.
fn hop(p: &Profile) -> SshTarget {
    SshTarget {
        host: p.host.clone(),
        port: p.port,
        user: p.user.clone(),
        identity_file: p.identity_file.clone(),
        auth: auth(p.auth),
        keepalive: p.keepalive_interval,
        jump: None,
    }
}

/// Full target for a profile: jump hosts that are other profiles bring their own settings
/// (and their own jump hosts, earlier in the chain).
pub fn target_for(file: &ProfilesFile, id: &str) -> Result<SshTarget, String> {
    let p = file.profile(id).ok_or("This profile no longer exists.")?;
    let mut target = hop(p);
    if !p.jump_hosts.is_empty() {
        let jumps = file
            .jump_chain(id)
            .into_iter()
            .map(|h| match h {
                Ok(profile) => Ok(SshTarget {
                    jump: Some(Vec::new()),
                    ..hop(profile)
                }),
                Err(inline) => SshTarget::parse(inline)
                    .map_err(|e| format!("Jump host '{inline}' in '{}': {e}", p.name)),
            })
            .collect::<Result<Vec<_>, _>>()?;
        target.jump = Some(jumps);
    }
    Ok(target)
}

fn check_inline_jumps(file: &ProfilesFile) -> Result<(), String> {
    let mut problems = Vec::new();
    for p in &file.profiles {
        for j in &p.jump_hosts {
            if file.profile(j).is_none() {
                if let Err(e) = SshTarget::parse(j) {
                    problems.push(format!("jump host '{j}' in '{}': {e}", p.name));
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

#[derive(Serialize)]
pub struct ProfilesResponse {
    profiles: ProfilesFile,
    /// Shown once, e.g. when profiles.toml had a syntax error.
    warning: Option<String>,
}

#[tauri::command]
pub fn profiles_get(store: State<'_, ProfileStore>) -> ProfilesResponse {
    ProfilesResponse {
        profiles: store.file.read().clone(),
        warning: store.warning.lock().take(),
    }
}

impl ProfileStore {
    /// Targets of every saved profile (for moving their saved passwords into the vault).
    pub fn all_targets(&self) -> Vec<SshTarget> {
        let file = self.file.read();
        file.profiles
            .iter()
            .filter_map(|p| target_for(&file, &p.id).ok())
            .collect()
    }
}

/// Validate and save the whole file; returns it as stored (sanitized).
#[tauri::command]
pub fn profiles_save(
    app: tauri::AppHandle,
    store: State<'_, ProfileStore>,
    profiles: ProfilesFile,
) -> CmdResult<ProfilesFile> {
    let saved = store.save(profiles)?;
    crate::sync::changed(&app);
    Ok(saved)
}

impl ProfileStore {
    /// The profiles as they are now.
    pub fn snapshot(&self) -> ProfilesFile {
        self.file.read().clone()
    }

    /// Validate, write `profiles.toml`, and keep it; returns the file as stored (sanitized).
    pub fn save(&self, profiles: ProfilesFile) -> CmdResult<ProfilesFile> {
        let store = self;
        let profiles = profiles.sanitized();
        profiles
            .validate()
            .map_err(|e| CommandError::Other(e.to_string()))?;
        check_inline_jumps(&profiles).map_err(CommandError::Other)?;
        if let Some(paths) = &store.paths {
            profiles
                .save(&paths.profiles())
                .map_err(|e| CommandError::Other(e.to_string()))?;
        }
        *store.file.write() = profiles.clone();
        Ok(profiles)
    }
}

#[derive(Serialize)]
pub struct ProfileTarget {
    target: SshTarget,
    /// Where it resolves to, e.g. `deploy@web (10.0.0.5:22) via bastion`.
    summary: String,
}

#[tauri::command]
pub fn profile_target(store: State<'_, ProfileStore>, id: String) -> CmdResult<ProfileTarget> {
    let target = target_for(&store.file.read(), &id).map_err(CommandError::Other)?;
    Ok(ProfileTarget {
        summary: summary_of(&target),
        target,
    })
}

/// The target an (unsaved) profile would connect to.
fn draft_target(store: &ProfileStore, profile: Profile) -> CmdResult<SshTarget> {
    let mut file = store.file.read().clone();
    file.profiles.retain(|p| p.id != profile.id);
    let id = profile.id.clone();
    file.profiles.push(profile);
    let file = file.sanitized();
    check_inline_jumps(&file).map_err(CommandError::Other)?;
    target_for(&file, &id).map_err(CommandError::Other)
}

#[derive(Serialize)]
pub struct ProfilePreview {
    target: SshTarget,
    summary: String,
    /// A password for this user@host is saved in the Keychain.
    password_saved: bool,
}

/// Where an (unsaved) profile would connect, for the editor's preview and "Test connection".
#[tauri::command]
pub async fn profile_preview(
    store: State<'_, ProfileStore>,
    secrets: State<'_, Secrets>,
    profile: Profile,
) -> CmdResult<ProfilePreview> {
    let target = draft_target(&store, profile)?;
    let key = password_key_for(&target);
    let password_saved = blocking(&secrets, move |s| s.get(&key))
        .await
        .map(|v| v.is_some())
        // A Keychain problem shouldn't break the preview.
        .unwrap_or(false);
    Ok(ProfilePreview {
        summary: summary_of(&target),
        target,
        password_saved,
    })
}

/// Save (or with `None`, forget) the login password for the host this profile connects to.
#[tauri::command]
pub async fn profile_password(
    app: tauri::AppHandle,
    store: State<'_, ProfileStore>,
    secrets: State<'_, Secrets>,
    profile: Profile,
    password: Option<String>,
) -> CmdResult<()> {
    let key = password_key_for(&draft_target(&store, profile)?);
    blocking(&secrets, move |s| match password {
        Some(p) if !p.is_empty() => s.set(&key, &p),
        _ => s.delete(&key),
    })
    .await?;
    crate::sync::changed(&app);
    Ok(())
}

fn summary_of(target: &SshTarget) -> String {
    let opts = SshOptions::from_home(&crate::ssh::home());
    let r = termex_ssh::resolve(target, opts.ssh_config.as_deref(), &opts.default_identities);
    crate::ssh::summarize(&r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use termex_config::Profile;

    fn profile(id: &str, host: &str, jumps: &[&str]) -> Profile {
        Profile {
            id: id.into(),
            name: id.into(),
            group: None,
            host: host.into(),
            port: None,
            user: Some(format!("{id}-user")),
            identity_file: None,
            auth: ProfileAuth::Auto,
            jump_hosts: jumps.iter().map(|s| s.to_string()).collect(),
            keepalive_interval: None,
            color: None,
            favorite: false,
            imported_from: None,
        }
    }

    #[test]
    fn builds_targets_with_jump_chains() {
        let file = ProfilesFile {
            profiles: vec![
                Profile {
                    auth: ProfileAuth::Password,
                    keepalive_interval: Some(10),
                    ..profile("web", "10.0.0.5", &["b2", "ops@gw:2022"])
                },
                Profile {
                    port: Some(2200),
                    ..profile("b2", "b2.example.com", &["b1"])
                },
                profile("b1", "b1.example.com", &[]),
            ],
            ..Default::default()
        };
        let t = target_for(&file, "web").unwrap();
        assert_eq!(t.host, "10.0.0.5");
        assert_eq!(t.auth, AuthMethod::Password);
        assert_eq!(t.keepalive, Some(10));
        let hops: Vec<String> = t.jump.unwrap().iter().map(SshTarget::label).collect();
        assert_eq!(
            hops,
            [
                "b1-user@b1.example.com",
                "b2-user@b2.example.com:2200",
                "ops@gw:2022"
            ]
        );

        // No jump hosts: leave it to ~/.ssh/config.
        assert_eq!(target_for(&file, "b1").unwrap().jump, None);
        assert!(target_for(&file, "missing").is_err());
    }

    #[test]
    fn rejects_bad_inline_jump() {
        let file = ProfilesFile {
            profiles: vec![profile("web", "h", &["bad:port"])],
            ..Default::default()
        };
        assert!(check_inline_jumps(&file).unwrap_err().contains("bad:port"));
        assert!(target_for(&file, "web").is_err());
    }
}
