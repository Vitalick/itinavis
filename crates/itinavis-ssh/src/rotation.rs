//! An interactive rotation is bound to the exact pair of fingerprints shown.
//! Never discard unrelated keys, aliases, markers, comments or a concurrent edit.
use super::*;
use std::fs;

impl HostKey {
    pub(super) async fn replace_verified(
        &self,
        key: &PublicKey,
        fingerprint: String,
        tx: &async_channel::Sender<LoginEvent>,
        writes: &std::sync::Mutex<()>,
    ) -> Result<bool, ConnectError> {
        let blocked = || ConnectError::ChangedKey(fingerprint.clone());
        if !fs::symlink_metadata(&self.path)?.is_file() {
            return Err(blocked());
        }
        let before = fs::read_to_string(&self.path)?;
        let known = known_hosts::known_host_keys_path(&self.host, self.port, &self.path)?;
        let mut same = known
            .iter()
            .filter(|(_, k)| k.algorithm() == key.algorithm());
        let Some((_, old)) = same.next().or_else(|| {
            if known.len() == 1 {
                known.first()
            } else {
                None
            }
        }) else {
            return Err(blocked());
        };
        if same.next().is_some() || old.key_data() == key.key_data() {
            return Err(blocked());
        }
        let previous = format!("{} {}", old.algorithm(), old.fingerprint(HashAlg::Sha256));
        let authority = if self.port == 22 {
            self.host.clone()
        } else {
            format!("[{}]:{}", self.host, self.port)
        };
        // Require an exact host entry. Never rewrite a list of aliases, an
        // ambiguous hash or another endpoint with the same server key.
        let public = key.to_openssh().map_err(|_| blocked())?;
        let mut parts = public.split_whitespace();
        let (kind, data) = parts.next().zip(parts.next()).ok_or_else(blocked)?;
        let mut replaced = false;
        let mut after = String::with_capacity(before.len());
        for line in before.split_inclusive('\n') {
            if let Some(entry) = line
                .strip_prefix(&authority)
                .and_then(|s| s.strip_prefix(' '))
                && let Some((_, rest)) = entry.split_once(' ')
            {
                let (encoded, tail) =
                    rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()));
                if keys::parse_public_key_base64(encoded)
                    .is_ok_and(|k| k.key_data() == old.key_data())
                {
                    if replaced {
                        return Err(blocked());
                    }
                    after.push_str(&format!("{authority} {kind} {data}{tail}"));
                    replaced = true;
                    continue;
                }
            }
            after.push_str(line);
        }
        if !replaced {
            return Err(blocked());
        }
        let question = Prompt::ReplaceHost {
            previous: previous.clone(),
            algorithm: key.algorithm().to_string(),
            fingerprint: fingerprint.clone(),
        };
        let Answer::ReplaceHost {
            previous: confirmed,
            fingerprint: accepted,
        } = login::ask(tx, question).await?
        else {
            return Err(ConnectError::Cancelled);
        };
        if confirmed != previous || accepted != fingerprint {
            return Err(blocked());
        }
        let _guard = writes.lock().unwrap_or_else(|e| e.into_inner());
        if !fs::symlink_metadata(&self.path)?.is_file()
            || fs::read_to_string(&self.path)? != before
            || !matches!(self.known(key), Err(ConnectError::ChangedKey(_)))
        {
            return Err(blocked());
        }
        itinavis_config::write_config(&self.path, after.as_bytes())?;
        if !self.known(key)? {
            return Err(blocked());
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keys::{Algorithm, PrivateKey};
    use russh::client::Handler;

    #[test]
    fn only_a_verified_rotation_updates_the_matching_endpoint() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("known_hosts");
        let old = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let new = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let old_key = old.public_key().to_openssh().unwrap();
        let new_key = new.public_key().to_openssh().unwrap();
        let unrelated = format!("# retained\r\nalias.test {old_key}\r\n");
        let before = format!("{unrelated}[server.test]:2222 {old_key} old comment\r\n");
        let rt = Builder::new_current_thread().enable_all().build().unwrap();
        for case in ["reject", "stale", "changed", "accept", "revoked"] {
            fs::write(&path, &before).unwrap();
            let (events, rx) = async_channel::bounded(2);
            let mut handler = HostKey {
                host: "server.test".into(),
                port: 2222,
                path: path.clone(),
                confirmation: None,
                events: Some(events),
                forwarding: None,
            };
            rt.block_on(async {
                if case == "revoked" {
                    fs::write(&path, format!("{before}@revoked * {new_key}\n")).unwrap();
                    assert!(matches!(
                        handler.check_server_key(new.public_key()).await,
                        Err(ConnectError::RevokedKey(_))
                    ));
                    return;
                }
                let respond = async {
                    assert!(matches!(
                        rx.recv().await.unwrap(),
                        LoginEvent::Stage(Stage::HostKey)
                    ));
                    let LoginEvent::Prompt(
                        Prompt::ReplaceHost {
                            previous,
                            mut fingerprint,
                            ..
                        },
                        reply,
                    ) = rx.recv().await.unwrap()
                    else {
                        panic!("expected a verification prompt")
                    };
                    assert!(
                        previous
                            .contains(&old.public_key().fingerprint(HashAlg::Sha256).to_string())
                    );
                    assert_eq!(
                        fingerprint,
                        new.public_key().fingerprint(HashAlg::Sha256).to_string()
                    );
                    if case == "changed" {
                        fs::write(&path, format!("{before}# concurrent edit")).unwrap();
                    }
                    if case == "stale" {
                        fingerprint.push('!');
                    }
                    reply
                        .try_send(if case == "reject" {
                            Answer::Trust
                        } else {
                            Answer::ReplaceHost {
                                previous,
                                fingerprint,
                            }
                        })
                        .unwrap();
                };
                let (result, ()) =
                    tokio::join!(handler.check_server_key(new.public_key()), respond);
                let actual = fs::read_to_string(&path).unwrap();
                if case == "accept" {
                    assert!(result.unwrap());
                    assert_eq!(
                        actual,
                        format!("{unrelated}[server.test]:2222 {new_key} old comment\r\n")
                    );
                } else {
                    assert!(result.is_err());
                    assert_eq!(
                        actual,
                        if case == "changed" {
                            format!("{before}# concurrent edit")
                        } else {
                            before.clone()
                        }
                    );
                }
            });
        }
    }
}
