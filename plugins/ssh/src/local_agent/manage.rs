//! Explicit changes in the local OpenSSH agent. Never forward a key to a remote session.
use super::{Agent, ConnectError, LocalAgent};
use crate::{AgentIdentity, keys, wire::AgentKey};
use std::{io, time::Duration};

fn describe(identity: &AgentIdentity) -> AgentKey {
    let key = identity.public_key();
    AgentKey {
        algorithm: key.algorithm().to_string(),
        fingerprint: key.fingerprint(keys::HashAlg::Sha256).to_string(),
        comment: identity.comment().to_owned(),
        certificate: matches!(identity, AgentIdentity::Certificate { .. }),
    }
}

async fn update(
    agent: &mut LocalAgent,
    remove: Option<&str>,
    add: Option<&keys::PrivateKey>,
) -> Result<Vec<AgentKey>, ConnectError> {
    if let Some(fp) = remove {
        // Look up by identity again so a refresh or concurrent agent update
        // cannot cause a different key at the same row to be removed.
        let key = agent
            .request_identities()
            .await?
            .into_iter()
            .find(|i| matches!(i, AgentIdentity::PublicKey { .. }) && describe(i).fingerprint == fp)
            .ok_or(ConnectError::KeyUnavailable)?;
        agent.remove_identity(&key.public_key()).await?;
    }
    if let Some(key) = add {
        agent.add_identity(key, &[]).await?;
    }
    Ok(agent
        .request_identities()
        .await?
        .iter()
        .map(describe)
        .collect())
}

fn run(
    remove: Option<&str>,
    add: Option<&keys::PrivateKey>,
) -> Result<Vec<AgentKey>, ConnectError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(12), async {
                let mut agent = super::connect(Agent::OpenSsh).await?;
                update(&mut agent, remove, add).await
            })
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
        })
}

pub fn agent_keys(remove: Option<&str>) -> Result<Vec<AgentKey>, ConnectError> {
    run(remove, None)
}

pub fn add_identity(text: &str, passphrase: &str) -> Result<Vec<AgentKey>, ConnectError> {
    let key = keys::decode_secret_key(text, (!passphrase.is_empty()).then_some(passphrase))
        .map_err(|_| ConnectError::UnlockKey)?;
    run(None, Some(&key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::keys::agent::{client::AgentClient, server};

    #[test]
    #[ignore = "Use an isolated, empty OpenSSH agent and ITINAVIS_TEST_AGENT=disposable"]
    fn disposable_openssh_agent_round_trip() {
        assert_eq!(
            std::env::var("ITINAVIS_TEST_AGENT").as_deref(),
            Ok("disposable")
        );
        assert!(
            agent_keys(None).unwrap().is_empty(),
            "expected an empty test agent"
        );
        let key = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519).unwrap();
        let fingerprint = key
            .public_key()
            .fingerprint(keys::HashAlg::Sha256)
            .to_string();
        let text = key.to_openssh(keys::ssh_key::LineEnding::LF).unwrap();
        let added = add_identity(&text, "").unwrap();
        let listed = agent_keys(None).unwrap();
        let remaining = agent_keys(Some(&fingerprint)).unwrap();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].fingerprint, fingerprint);
        assert_eq!(added, listed);
        assert!(remaining.is_empty());
    }

    #[test]
    #[ignore = "Run with no OpenSSH agent listening"]
    fn unavailable_openssh_agent_is_not_an_empty_key_list() {
        assert!(matches!(
            agent_keys(None),
            Err(
                ConnectError::Keys(keys::Error::BadAuthSock | keys::Error::IO(_))
                    | ConnectError::Io(_)
            )
        ));
    }

    #[tokio::test]
    async fn agent_keys_add_list_and_remove_only_the_selected_identity() {
        let (client, peer) = tokio::io::duplex(8192);
        let (tx, rx) = async_channel::unbounded::<io::Result<_>>();
        let task = tokio::spawn(server::serve(Box::pin(rx), ()));
        tx.send(Ok(peer)).await.unwrap();
        let mut agent = AgentClient::connect(client).dynamic();
        let key = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519).unwrap();
        let rows = update(&mut agent, None, Some(&key)).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].algorithm, "ssh-ed25519");
        assert_eq!(
            rows[0].fingerprint,
            key.public_key()
                .fingerprint(keys::HashAlg::Sha256)
                .to_string()
        );
        assert!(update(&mut agent, Some("stale"), None).await.is_err());
        assert_eq!(update(&mut agent, None, None).await.unwrap(), rows);
        assert!(
            update(&mut agent, Some(&rows[0].fingerprint), None)
                .await
                .unwrap()
                .is_empty()
        );
        drop((agent, tx));
        task.await.unwrap().unwrap();
    }
}
