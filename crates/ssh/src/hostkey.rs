//! Server identity check against OpenSSH `known_hosts`, asking the user for unknown servers.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use russh::client;
use russh::keys::{HashAlg, PublicKey, PublicKeyOrCertificate};

use crate::output::LoginOutput;
use crate::{PromptRequest, PromptResponse, Prompter};

/// Why the server was rejected, for a clear error message (russh only reports "unknown key").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejection {
    Declined,
    Changed { known_hosts: PathBuf, line: usize },
    Error(String),
}

pub struct ClientHandler {
    pub host: String,
    pub port: u16,
    pub known_hosts: PathBuf,
    pub prompter: Prompter,
    /// Held only for a plain assignment, never across `.await`.
    pub rejection: Arc<Mutex<Option<Rejection>>>,
    /// Where to print the server's banner; empty once the login is over.
    pub(crate) login_output: LoginOutput,
}

impl ClientHandler {
    fn reject(&self, why: Rejection) -> bool {
        *self.rejection.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
        false
    }

    async fn verify(&self, key: &PublicKey) -> bool {
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let key_type = key.algorithm().to_string();
        match russh::keys::check_known_hosts_path(&self.host, self.port, key, &self.known_hosts) {
            Ok(true) => true,
            Ok(false) => {
                let answer = (self.prompter)(PromptRequest::HostKeyUnknown {
                    host: self.host.clone(),
                    port: self.port,
                    key_type,
                    fingerprint,
                })
                .await;
                match answer {
                    PromptResponse::AcceptHostKey { save } => {
                        if save {
                            if let Err(e) = russh::keys::known_hosts::learn_known_hosts_path(
                                &self.host,
                                self.port,
                                key,
                                &self.known_hosts,
                            ) {
                                // Still connect: the user accepted it for this session.
                                tracing::warn!(error = %e, "could not save host key to known_hosts");
                            }
                        }
                        true
                    }
                    _ => self.reject(Rejection::Declined),
                }
            }
            Err(russh::keys::Error::KeyChanged { line }) => {
                // Never accepted: tell the user, then refuse.
                let _ = (self.prompter)(PromptRequest::HostKeyChanged {
                    host: self.host.clone(),
                    port: self.port,
                    key_type,
                    fingerprint,
                    known_hosts: self.known_hosts.display().to_string(),
                    line,
                })
                .await;
                self.reject(Rejection::Changed {
                    known_hosts: self.known_hosts.clone(),
                    line,
                })
            }
            Err(e) => self.reject(Rejection::Error(e.to_string())),
        }
    }
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            // Host certificates (@cert-authority) aren't supported yet; verify the certified key
            // itself like a plain host key.
            PublicKeyOrCertificate::Certificate(cert) => PublicKey::from(cert.public_key().clone()),
        };
        Ok(self.verify(&key).await)
    }

    /// Text the server sends before login, such as a legal notice or how to log in.
    async fn auth_banner(
        &mut self,
        banner: &str,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // Copied out first: the lock is never held across `.await`.
        let out = self
            .login_output
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(out) = out {
            out.server_text("", banner).await;
        }
        Ok(())
    }
}
