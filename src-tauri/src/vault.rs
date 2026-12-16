//! Vault commands: set up, unlock, lock, change password, turn off, and list/reveal/delete
//! what's stored. The vault itself lives in `termex_secrets`; secrets are routed to it
//! (instead of the Keychain) by [`Secrets`].
//!
//! The master password can be remembered in the Keychain so the vault unlocks by itself.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use termex_config::Paths;
use termex_secrets::{SecretStore, Vault, VaultError};

use crate::commands::{CmdResult, CommandError};
use crate::config::AppConfig;
use crate::profiles::ProfileStore;
use crate::ssh::{Secrets, blocking, secret_keys_for};

/// Keychain entry holding the master password when "Unlock automatically" is on.
const REMEMBERED: &str = "vault-master-password";
/// Sent to the UI whenever the vault's state changes (e.g. it locked itself).
const EVENT: &str = "vault-changed";
const MIN_PASSWORD_LEN: usize = 8;

#[derive(Serialize)]
pub struct VaultStatus {
    enabled: bool,
    unlocked: bool,
    /// The master password is saved in the Keychain (unlocks without asking).
    remembered: bool,
}

fn vault(secrets: &Secrets) -> CmdResult<Arc<Vault>> {
    secrets
        .0
        .vault()
        .ok_or_else(|| CommandError::Other(VaultError::Missing.to_string()))
}

fn changed(app: &AppHandle) {
    let _ = app.emit(EVENT, ());
}

fn check_new_password(password: &str) -> CmdResult<()> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(CommandError::Other(format!(
            "Use at least {MIN_PASSWORD_LEN} characters for the master password."
        )));
    }
    Ok(())
}

fn remember(s: &termex_secrets::Secrets, password: Option<&str>) {
    let result = match password {
        Some(p) => s.keychain().set(REMEMBERED, p),
        None => s.keychain().delete(REMEMBERED),
    };
    if let Err(e) = result {
        tracing::warn!(error = %e, "could not update the remembered master password");
    }
}

#[tauri::command]
pub async fn vault_status(secrets: State<'_, Secrets>) -> CmdResult<VaultStatus> {
    let Some(v) = secrets.0.vault() else {
        return Ok(VaultStatus {
            enabled: false,
            unlocked: false,
            remembered: false,
        });
    };
    let remembered = blocking(&secrets, |s| s.keychain().get(REMEMBERED))
        .await
        .map(|p| p.is_some())
        .unwrap_or(false);
    Ok(VaultStatus {
        enabled: true,
        unlocked: v.is_unlocked(),
        remembered,
    })
}

/// Set up the vault, and move the saved passwords of every profile into it.
#[tauri::command]
pub async fn vault_create(
    app: AppHandle,
    secrets: State<'_, Secrets>,
    profiles: State<'_, ProfileStore>,
    password: String,
    remember_password: bool,
) -> CmdResult<()> {
    check_new_password(&password)?;
    let Some(paths) = Paths::resolve() else {
        return Err(CommandError::Other(
            "No home directory to keep the vault in.".into(),
        ));
    };
    if secrets.0.vault().is_some() {
        return Err(CommandError::Other(VaultError::Exists.to_string()));
    }
    let keys: Vec<String> = profiles
        .all_targets()
        .iter()
        .flat_map(secret_keys_for)
        .collect();
    blocking(&secrets, move |s| -> Result<(), VaultError> {
        let v = Arc::new(Vault::new(paths.vault()));
        v.create(&password)?;
        s.set_vault(Some(v));
        // Reading through the router moves each one from the Keychain into the vault.
        for key in keys {
            let _ = s.get(&key);
        }
        remember(s, remember_password.then_some(password.as_str()));
        Ok(())
    })
    .await?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn vault_unlock(
    app: AppHandle,
    secrets: State<'_, Secrets>,
    password: String,
    remember_password: bool,
) -> CmdResult<()> {
    let v = vault(&secrets)?;
    blocking(&secrets, move |s| -> Result<(), VaultError> {
        v.unlock(&password)?;
        remember(s, remember_password.then_some(password.as_str()));
        Ok(())
    })
    .await?;
    changed(&app);
    Ok(())
}

/// Unlock with the password remembered in the Keychain. False if there is none (or it no
/// longer works, in which case it's forgotten).
#[tauri::command]
pub async fn vault_unlock_remembered(
    app: AppHandle,
    secrets: State<'_, Secrets>,
) -> CmdResult<bool> {
    let v = vault(&secrets)?;
    if v.is_unlocked() {
        return Ok(true);
    }
    let ok = blocking(&secrets, move |s| -> Result<bool, VaultError> {
        let Ok(Some(password)) = s.keychain().get(REMEMBERED) else {
            return Ok(false);
        };
        match v.unlock(&password) {
            Ok(()) => Ok(true),
            Err(VaultError::WrongPassword) => {
                remember(s, None);
                Ok(false)
            }
            Err(e) => Err(e),
        }
    })
    .await?;
    if ok {
        changed(&app);
    }
    Ok(ok)
}

#[tauri::command]
pub fn vault_lock(app: AppHandle, secrets: State<'_, Secrets>) -> CmdResult<()> {
    vault(&secrets)?.lock();
    changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn vault_change_password(
    app: AppHandle,
    secrets: State<'_, Secrets>,
    old_password: String,
    new_password: String,
) -> CmdResult<()> {
    check_new_password(&new_password)?;
    let v = vault(&secrets)?;
    blocking(&secrets, move |s| -> Result<(), VaultError> {
        v.change_password(&old_password, &new_password)?;
        // Keep "unlock automatically" working.
        if matches!(s.keychain().get(REMEMBERED), Ok(Some(_))) {
            remember(s, Some(&new_password));
        }
        Ok(())
    })
    .await?;
    changed(&app);
    Ok(())
}

/// Turn the vault off: its secrets go back to the Keychain and the file is deleted.
#[tauri::command]
pub async fn vault_disable(
    app: AppHandle,
    secrets: State<'_, Secrets>,
    password: String,
) -> CmdResult<()> {
    let v = vault(&secrets)?;
    blocking(&secrets, move |s| -> Result<(), String> {
        v.unlock(&password).map_err(|e| e.to_string())?;
        let entries = v.export().map_err(|e| e.to_string())?;
        for (key, secret) in &entries {
            s.keychain().set(key, secret).map_err(|e| {
                format!(
                    "Could not move a password to the {}: {e}",
                    termex_secrets::KEYCHAIN_NAME
                )
            })?;
        }
        v.destroy().map_err(|e| e.to_string())?;
        s.set_vault(None);
        remember(s, None);
        Ok(())
    })
    .await?;
    changed(&app);
    Ok(())
}

/// Turn "unlock automatically" on (checks `password` first) or off (`None`).
#[tauri::command]
pub async fn vault_set_remembered(
    app: AppHandle,
    secrets: State<'_, Secrets>,
    password: Option<String>,
) -> CmdResult<()> {
    let v = vault(&secrets)?;
    blocking(&secrets, move |s| -> Result<(), VaultError> {
        if let Some(p) = &password {
            v.verify(p)?;
        }
        remember(s, password.as_deref());
        Ok(())
    })
    .await?;
    changed(&app);
    Ok(())
}

/// Names of what's stored (the UI turns them into labels). Requires the vault unlocked.
#[tauri::command]
pub fn vault_entries(secrets: State<'_, Secrets>) -> CmdResult<Vec<String>> {
    vault(&secrets)?
        .keys()
        .map_err(|e| CommandError::Other(e.to_string()))
}

#[tauri::command]
pub fn vault_reveal(secrets: State<'_, Secrets>, key: String) -> CmdResult<String> {
    vault(&secrets)?
        .get(&key)
        .map_err(|e| CommandError::Other(e.to_string()))?
        .ok_or_else(|| CommandError::Other("Not in the vault.".into()))
}

#[tauri::command]
pub fn vault_delete(secrets: State<'_, Secrets>, key: String) -> CmdResult<()> {
    vault(&secrets)?
        .delete(&key)
        .map_err(|e| CommandError::Other(e.to_string()))
}

/// Lock the vault after `vault.auto_lock_minutes` without use.
pub fn start_auto_lock(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        loop {
            tick.tick().await;
            let minutes = app.state::<AppConfig>().settings().vault.auto_lock_minutes;
            if minutes == 0 {
                continue;
            }
            let Some(v) = app.state::<Secrets>().0.vault() else {
                continue;
            };
            if v.idle()
                .is_some_and(|idle| idle >= Duration::from_secs(u64::from(minutes) * 60))
            {
                v.lock();
                tracing::info!(minutes, "vault locked after inactivity");
                changed(&app);
            }
        }
    });
}
