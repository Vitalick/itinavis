//! User-directed SSH login. Every interaction belongs to this transport and
//! ends when its event receiver is dropped. Secrets are never status messages.
use super::*;
use async_channel::Sender;
use client::AuthResult;
use russh::{MethodKind, MethodSet};
use std::collections::BTreeSet;
#[cfg(test)]
mod tests;

type Handle = client::Handle<HostKey>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AuthMethod {
    #[default]
    Auto,
    /// Try the local agent and user-selected identities only.
    PublicKey,
    /// Public key, then interactive prompts, then a password.
    PreferInteractive,
    Name,
    Agent(Agent),
    Key(PathBuf),
    Password,
    Interactive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Resolve,
    Network,
    Gateway,
    Handshake,
    HostKey,
    Name,
    Agent,
    Key,
    Password,
    Interactive,
    SecondFactor,
    Forward(u16),
    Terminal,
    Files,
}

/// A local key protected by the application. The vault password stays
/// separate from both the SSH passphrase and the remote password.
pub type UnlockIdentity = Box<dyn Fn(&str) -> Option<Zeroizing<String>> + Send + Sync>;
pub struct ManagedKey {
    pub id: PathBuf,
    pub name: String,
    pub fingerprint: Option<String>,
    pub unlock: UnlockIdentity,
}

pub const MANAGED_PREFIX: &str = "itinavis-key:";

pub struct Guide {
    pub managed: Vec<ManagedKey>,
    pub method: AuthMethod,
    pub host: String,
    /// User-selected keys for this endpoint only.
    pub keys: Vec<PathBuf>,
    pub preferred: Option<String>,
    pub events: Sender<LoginEvent>,
}

pub struct Candidate {
    pub name: String,
    pub fingerprint: Option<String>,
    pub method: AuthMethod,
}

pub enum Prompt {
    Host {
        algorithm: String,
        fingerprint: String,
    },
    ReplaceHost {
        previous: String,
        algorithm: String,
        fingerprint: String,
    },
    Choose(Vec<Candidate>),
    UnlockVault(String),
    Passphrase {
        path: PathBuf,
        fingerprint: Option<String>,
    },
    Password {
        key_rejected: bool,
        second_factor: bool,
    },
    Challenge {
        instructions: String,
        prompts: Vec<String>,
    },
}

pub enum Answer {
    Trust,
    /// Separate consent, never fulfilled by the initial-trust response.
    ReplaceHost {
        previous: String,
        fingerprint: String,
    },
    Choose(usize),
    Secret(Zeroizing<String>),
    Responses(Zeroizing<Vec<String>>),
    Skip,
}

pub enum LoginEvent {
    Stage(Stage),
    /// Hash of the encrypted local key file. It is never sent over SSH.
    EncryptedKey([u8; 32]),
    Methods {
        password: bool,
        key: bool,
        interactive: bool,
    },
    Prompt(Prompt, Sender<Answer>),
    Accepted(AuthMethod, Option<String>),
}

async fn send(tx: &Sender<LoginEvent>, event: LoginEvent) -> Result<(), ConnectError> {
    tx.send(event).await.map_err(|_| ConnectError::Cancelled)
}

pub(super) async fn stage(tx: &Sender<LoginEvent>, value: Stage) -> Result<(), ConnectError> {
    send(tx, LoginEvent::Stage(value)).await
}

pub(super) async fn ask(tx: &Sender<LoginEvent>, value: Prompt) -> Result<Answer, ConnectError> {
    let (reply, receiver) = async_channel::bounded(1);
    send(tx, LoginEvent::Prompt(value, reply)).await?;
    receiver.recv().await.map_err(|_| ConnectError::Cancelled)
}

impl Guide {
    async fn notify_methods(&self, methods: &MethodSet) -> Result<(), ConnectError> {
        send(
            &self.events,
            LoginEvent::Methods {
                password: methods.contains(&MethodKind::Password),
                key: methods.contains(&MethodKind::PublicKey),
                interactive: methods.contains(&MethodKind::KeyboardInteractive),
            },
        )
        .await
    }

    pub(super) async fn authenticate(
        &self,
        ssh: &mut Handle,
        user: &str,
        secret: &str,
    ) -> Result<(), ConnectError> {
        let tx = &self.events;
        let mut method = self.method.clone();
        let mut fingerprint = None;
        let result = match &method {
            AuthMethod::Auto
            | AuthMethod::PreferInteractive
            | AuthMethod::PublicKey
            | AuthMethod::Name => {
                stage(tx, Stage::Name).await?;
                ssh.authenticate_none(user).await?
            }
            AuthMethod::Password => password(ssh, user, tx, secret, false, false).await?,
            AuthMethod::Key(path) => {
                let (result, fp) = self
                    .key(ssh, user, path, secret)
                    .await?
                    .ok_or(ConnectError::Cancelled)?;
                fingerprint = Some(fp);
                result
            }
            AuthMethod::Interactive => interactive(ssh, user, tx).await?,
            AuthMethod::Agent(which) => {
                let (result, fp) = self
                    .agent(ssh, user, *which)
                    .await?
                    .ok_or(ConnectError::NoIdentity)?;
                fingerprint = Some(fp);
                result
            }
        };
        let mut result = result;
        if matches!(
            method,
            AuthMethod::Auto | AuthMethod::PublicKey | AuthMethod::PreferInteractive
        ) {
            let key_only = method == AuthMethod::PublicKey;
            let prefer_prompts = method == AuthMethod::PreferInteractive;
            method = AuthMethod::Name;
            if let AuthResult::Failure {
                remaining_methods,
                partial_success: false,
            } = &result
            {
                self.notify_methods(remaining_methods).await?;
                let mut rejected = false;
                if remaining_methods.contains(&MethodKind::PublicKey) {
                    let mut seen = BTreeSet::new();
                    let agent = match self.agent(ssh, user, Agent::OpenSsh).await {
                        Err(ConnectError::NoIdentity) => None,
                        other => other?,
                    };
                    if let Some((answer, fp)) = agent {
                        seen.insert(fp.clone());
                        fingerprint = Some(fp);
                        method = AuthMethod::Agent(Agent::OpenSsh);
                        result = answer;
                        rejected = true;
                    }
                    if matches!(&result, AuthResult::Failure { remaining_methods, partial_success:false } if remaining_methods.contains(&MethodKind::PublicKey))
                    {
                        let mut candidates = discover(&self.host, &self.keys, &seen);
                        for identity in &self.managed {
                            if identity.fingerprint.as_ref().is_some_and(|fp| {
                                seen.contains(fp)
                                    || candidates
                                        .iter()
                                        .any(|c| c.fingerprint.as_ref() == Some(fp))
                            }) {
                                continue;
                            }
                            candidates.push(Candidate {
                                name: identity.name.clone(),
                                fingerprint: identity.fingerprint.clone(),
                                method: AuthMethod::Key(identity.id.clone()),
                            });
                        }
                        if !candidates.is_empty()
                            && let Some(index) = self.choose(&candidates).await?
                            && let AuthMethod::Key(path) = &candidates[index].method
                            && let Some((answer, fp)) = self.key(ssh, user, path, "").await?
                        {
                            fingerprint = Some(fp);
                            method = AuthMethod::Key(path.clone());
                            result = answer;
                            rejected = true;
                        }
                    }
                }
                if let AuthResult::Failure {
                    remaining_methods,
                    partial_success: false,
                } = &result
                {
                    self.notify_methods(remaining_methods).await?;
                    if key_only {
                        return Err(ConnectError::Authentication);
                    }
                    if prefer_prompts
                        && remaining_methods.contains(&MethodKind::KeyboardInteractive)
                    {
                        method = AuthMethod::Interactive;
                        fingerprint = None;
                        result = interactive(ssh, user, tx).await?;
                        if matches!(&result,AuthResult::Failure{remaining_methods,partial_success:false} if remaining_methods.contains(&MethodKind::Password))
                        {
                            method = AuthMethod::Password;
                            result = password(ssh, user, tx, "", rejected, false).await?;
                        }
                    } else if remaining_methods.contains(&MethodKind::Password) {
                        method = AuthMethod::Password;
                        fingerprint = None;
                        result = password(ssh, user, tx, "", rejected, false).await?;
                    } else if remaining_methods.contains(&MethodKind::KeyboardInteractive) {
                        method = AuthMethod::Interactive;
                        fingerprint = None;
                        result = interactive(ssh, user, tx).await?;
                    }
                }
            }
        }
        // Continue multifactor login on this same transport. A second factor
        // is never backed by a saved password or offered for persistence.
        for _ in 0..4 {
            match result {
                AuthResult::Success => {
                    return send(tx, LoginEvent::Accepted(method, fingerprint)).await;
                }
                AuthResult::Failure {
                    remaining_methods,
                    partial_success,
                } => {
                    self.notify_methods(&remaining_methods).await?;
                    if !partial_success {
                        return Err(ConnectError::Authentication);
                    }
                    stage(tx, Stage::SecondFactor).await?;
                    result = if remaining_methods.contains(&MethodKind::KeyboardInteractive) {
                        interactive(ssh, user, tx).await?
                    } else if remaining_methods.contains(&MethodKind::Password) {
                        password(ssh, user, tx, "", false, true).await?
                    } else {
                        return Err(ConnectError::Authentication);
                    };
                }
            }
        }
        Err(ConnectError::Authentication)
    }

    async fn choose(&self, candidates: &[Candidate]) -> Result<Option<usize>, ConnectError> {
        if let Some(fp) = &self.preferred
            && let Some(index) = candidates
                .iter()
                .position(|c| c.fingerprint.as_ref() == Some(fp))
        {
            return Ok(Some(index));
        }
        if candidates.len() == 1 {
            return Ok(Some(0));
        }
        let choices = candidates
            .iter()
            .map(|c| Candidate {
                name: c.name.clone(),
                fingerprint: c.fingerprint.clone(),
                method: c.method.clone(),
            })
            .collect();
        match ask(&self.events, Prompt::Choose(choices)).await? {
            Answer::Choose(index) if index < candidates.len() => Ok(Some(index)),
            Answer::Skip => Ok(None),
            _ => Err(ConnectError::Cancelled),
        }
    }

    async fn agent(
        &self,
        ssh: &mut Handle,
        user: &str,
        which: Agent,
    ) -> Result<Option<(AuthResult, String)>, ConnectError> {
        stage(&self.events, Stage::Agent).await?;
        let (mut client, mut identities) = tokio::time::timeout(Duration::from_secs(5), async {
            let mut agent = super::local_agent(which).await?;
            let identities = agent.request_identities().await?;
            Ok::<_, ConnectError>((agent, identities))
        })
        .await
        .map_err(|_| ConnectError::NoIdentity)?
        .map_err(|_| ConnectError::NoIdentity)?;
        if identities.is_empty() {
            return Ok(None);
        }
        let mut seen = BTreeSet::new();
        identities
            .retain(|id| seen.insert(id.public_key().fingerprint(HashAlg::Sha256).to_string()));
        let candidates = identities
            .iter()
            .map(|id| Candidate {
                name: clean(id.comment()),
                fingerprint: Some(id.public_key().fingerprint(HashAlg::Sha256).to_string()),
                method: AuthMethod::Agent(which),
            })
            .collect::<Vec<_>>();
        let Some(index) = self.choose(&candidates).await? else {
            return Ok(None);
        };
        let id = identities.swap_remove(index);
        let fp = id.public_key().fingerprint(HashAlg::Sha256).to_string();
        let answer = super::use_identity(ssh, user, id, &mut client).await?;
        Ok(Some((answer, fp)))
    }

    async fn key(
        &self,
        ssh: &mut Handle,
        user: &str,
        path: &Path,
        secret: &str,
    ) -> Result<Option<(AuthResult, String)>, ConnectError> {
        stage(&self.events, Stage::Key).await?;
        let bytes = if path.to_str().is_some_and(|s| s.starts_with(MANAGED_PREFIX)) {
            let item = self
                .managed
                .iter()
                .find(|k| k.id == path)
                .ok_or(ConnectError::KeyUnavailable)?;
            match ask(&self.events, Prompt::UnlockVault(item.name.clone())).await? {
                Answer::Secret(pass) => (item.unlock)(&pass).ok_or(ConnectError::UnlockKey)?,
                Answer::Skip => return Ok(None),
                _ => return Err(ConnectError::Cancelled),
            }
        } else {
            key_text(path).ok_or(ConnectError::KeyUnavailable)?
        };
        let key = match keys::decode_secret_key(&bytes, None) {
            Ok(key) => key,
            Err(error)
                if matches!(error, keys::Error::KeyIsEncrypted)
                    || bytes.contains("ENCRYPTED")
                    || bytes.contains("Encryption: aes") =>
            {
                send(
                    &self.events,
                    LoginEvent::EncryptedKey(encrypted_key_id(&bytes)),
                )
                .await?;
                let pass = if secret.is_empty() {
                    let question = Prompt::Passphrase {
                        path: path.to_owned(),
                        fingerprint: key_fingerprint(&bytes),
                    };
                    match ask(&self.events, question).await? {
                        Answer::Secret(pass) => pass,
                        Answer::Skip => return Ok(None),
                        _ => return Err(ConnectError::Cancelled),
                    }
                } else {
                    Zeroizing::new(secret.to_string())
                };
                keys::decode_secret_key(&bytes, Some(&pass)).map_err(|_| ConnectError::UnlockKey)?
            }
            Err(_) => return Err(ConnectError::KeyUnavailable),
        };
        let fp = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let hash = if matches!(key.algorithm(), keys::Algorithm::Rsa { .. }) {
            ssh.best_supported_rsa_hash().await?.flatten()
        } else {
            None
        };
        let answer = ssh
            .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await?;
        Ok(Some((answer, fp)))
    }
}

async fn password(
    ssh: &mut Handle,
    user: &str,
    tx: &Sender<LoginEvent>,
    provided: &str,
    key_rejected: bool,
    second_factor: bool,
) -> Result<AuthResult, ConnectError> {
    if !second_factor {
        stage(tx, Stage::Password).await?;
    }
    let value = if provided.is_empty() {
        let Answer::Secret(value) = ask(
            tx,
            Prompt::Password {
                key_rejected,
                second_factor,
            },
        )
        .await?
        else {
            return Err(ConnectError::Cancelled);
        };
        value
    } else {
        Zeroizing::new(provided.to_string())
    };
    if value.is_empty() {
        return Err(ConnectError::Authentication);
    }
    Ok(ssh.authenticate_password(user, value.as_str()).await?)
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(512).collect()
}

async fn interactive(
    ssh: &mut Handle,
    user: &str,
    tx: &Sender<LoginEvent>,
) -> Result<AuthResult, ConnectError> {
    use client::KeyboardInteractiveAuthResponse as Response;
    stage(tx, Stage::Interactive).await?;
    let mut reply = ssh
        .authenticate_keyboard_interactive_start(user, None)
        .await?;
    for _ in 0..16 {
        match reply {
            Response::Success => return Ok(AuthResult::Success),
            Response::Failure {
                remaining_methods,
                partial_success,
            } => {
                return Ok(AuthResult::Failure {
                    remaining_methods,
                    partial_success,
                });
            }
            Response::InfoRequest {
                instructions,
                prompts,
                ..
            } if prompts.len() <= 8 => {
                let n = prompts.len();
                let question = Prompt::Challenge {
                    instructions: clean(&instructions),
                    prompts: prompts.iter().map(|p| clean(&p.prompt)).collect(),
                };
                let Answer::Responses(mut responses) = ask(tx, question).await? else {
                    return Err(ConnectError::Cancelled);
                };
                if n != responses.len() {
                    return Err(ConnectError::Cancelled);
                }
                reply = ssh
                    .authenticate_keyboard_interactive_respond(std::mem::take(&mut responses))
                    .await?;
            }
            _ => return Err(ConnectError::Authentication),
        }
    }
    Err(ConnectError::Authentication)
}

fn encrypted_key_id(bytes: &str) -> [u8; 32] {
    // A copy in the application vault and a file with different line endings
    // are the same identity. Re-encrypting the key invalidates the old answer.
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for line in bytes.trim().lines() {
        hash.update(line.as_bytes());
        hash.update(b"\n");
    }
    hash.finish().as_ref().try_into().expect("SHA256 length")
}

fn key_text(path: &Path) -> Option<Zeroizing<String>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = Zeroizing::new(String::new());
    file.take(1024 * 1024 + 1).read_to_string(&mut text).ok()?;
    (text.len() <= 1024 * 1024).then_some(text)
}

/// Inspect a user-selected private key without authenticating or asking for its passphrase.
pub fn key_fingerprint(text: &str) -> Option<String> {
    keys::PrivateKey::from_openssh(text)
        .or_else(|_| keys::decode_secret_key(text, None))
        .ok()
        .map(|k| k.public_key().fingerprint(HashAlg::Sha256).to_string())
}

fn discover(host: &str, saved: &[PathBuf], seen: &BTreeSet<String>) -> Vec<Candidate> {
    let mut paths = Vec::new();
    if let Some(home) = std::env::home_dir() {
        let ssh = home.join(".ssh");
        if let Some(config) = key_text(&ssh.join("config")) {
            paths.extend(configured(&home, host, &config));
        }
        if paths.is_empty() {
            paths.extend(["id_ed25519", "id_ecdsa", "id_rsa"].map(|s| ssh.join(s)));
        }
    }
    paths.extend_from_slice(saved);
    let mut fingerprints = seen.clone();
    paths
        .into_iter()
        .filter_map(|path| {
            if path.to_str().is_some_and(|s| s.starts_with(MANAGED_PREFIX)) || !path.is_file() {
                return None;
            }
            let bytes = key_text(&path)?;
            let fingerprint = key_fingerprint(&bytes);
            if fingerprint
                .as_ref()
                .is_some_and(|s| !fingerprints.insert(s.clone()))
            {
                return None;
            }
            Some(Candidate {
                name: path.to_string_lossy().to_string(),
                fingerprint,
                method: AuthMethod::Key(path),
            })
        })
        .collect()
}

// Only literal IdentityFile entries. Never execute commands or expand arbitrary
// substitutions found in an SSH config.
fn configured(home: &Path, host: &str, config: &str) -> Vec<PathBuf> {
    let mut matches = true;
    let mut paths = Vec::new();
    for line in config.lines() {
        let Some((key, value)) = line
            .trim()
            .split_once(|c: char| c == '=' || c.is_whitespace())
        else {
            continue;
        };
        let value = value
            .trim()
            .trim_start_matches('=')
            .trim()
            .trim_matches('"');
        if key.eq_ignore_ascii_case("host") {
            matches = !value.contains('!')
                && value
                    .split_whitespace()
                    .any(|h| h == "*" || h.eq_ignore_ascii_case(host));
        } else if key.eq_ignore_ascii_case("match") {
            matches = false;
        } else if matches && key.eq_ignore_ascii_case("identityfile") && !value.contains(['%', '$'])
        {
            let path = value
                .strip_prefix("~/")
                .map_or_else(|| PathBuf::from(value), |s| home.join(s));
            if path.is_absolute() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}
