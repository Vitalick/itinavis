use super::*;
use keys::{Algorithm, PrivateKey};
use russh::keys::agent::client::AgentClient;
use russh::server::{self, Auth};

struct Demo;

type AgentSocket = tokio::io::DuplexStream;
thread_local! {
    static ISOLATED_OPENSSH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static AGENT: std::cell::RefCell<Option<Sender<io::Result<AgentSocket>>>> = const { std::cell::RefCell::new(None) };
}

pub(super) async fn test_agent() -> Option<LocalAgent> {
    if ISOLATED_OPENSSH.get() {
        return local_agent::connect(Agent::OpenSsh).await.ok();
    }
    let (client, server) = tokio::io::duplex(8192);
    AGENT.with_borrow(|tx| tx.as_ref()?.try_send(Ok(server)).ok())?;
    Some(AgentClient::connect(client).dynamic())
}

#[test]
fn key_login_offers_only_after_success_and_reuses_the_matching_identity() {
    check_key_login(false);
}

#[test]
#[ignore = "requires a disposable empty OpenSSH agent in an isolated OS account"]
fn isolated_openssh_agent() {
    assert_eq!(
        std::env::var("ITINAVIS_DISPOSABLE_AGENT").as_deref(),
        Ok("1")
    );
    check_key_login(true);
}

fn check_key_login(system: bool) {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let fp = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("id_ed25519");
    key.write_openssh_file(&file, keys::ssh_key::LineEnding::LF)
        .unwrap();
    let login = |answer: Option<Answer>| {
        let expected = fp.clone();
        let mut answer = answer;
        // Each in-memory connection has its own generated host key.
        let hosts = tempfile::tempdir().unwrap();
        attempt(
            hosts.path(),
            "user",
            AuthMethod::Key(file.clone()),
            move |prompt| {
                let Prompt::AddToAgent { fingerprint } = prompt else {
                    panic!("unexpected prompt")
                };
                assert_eq!(fingerprint, expected);
                answer.take().expect("unexpected or repeated offer")
            },
        )
        .unwrap();
    };
    login(None);
    ISOLATED_OPENSSH.set(system);
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = (!system).then(|| {
        let (tx, rx) = async_channel::unbounded();
        AGENT.set(Some(tx));
        runtime.spawn(keys::agent::server::serve(Box::pin(rx), ()))
    });
    let identities = || {
        runtime.block_on(async {
            test_agent()
                .await
                .unwrap()
                .request_identities()
                .await
                .unwrap()
        })
    };
    assert!(identities().is_empty());
    login(Some(Answer::Skip));
    assert!(identities().is_empty());
    login(Some(Answer::AddToAgent));
    let ids = identities();
    assert_eq!(ids.len(), 1);
    assert_eq!(ids[0].public_key().key_data(), key.public_key().key_data());
    // A second sign-in must not prompt to decrypt the same key.
    key.encrypt(&mut rand::rng(), "test")
        .unwrap()
        .write_openssh_file(&file, keys::ssh_key::LineEnding::LF)
        .unwrap();
    login(None);
    AGENT.set(None);
    ISOLATED_OPENSSH.set(false);
    if let Some(server) = server {
        runtime.block_on(server).unwrap().unwrap();
    }
}

#[test]
fn encrypted_identity_is_portable_but_rotated_material_is_distinct() {
    assert_eq!(encrypted_key_id("a\nb\n"), encrypted_key_id("a\r\nb"));
    assert_ne!(encrypted_key_id("a\nb"), encrypted_key_id("a\nc"));
}

#[test]
fn stale_confirmation_cannot_supersede_another_tabs_host_key() {
    use russh::client::Handler;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("known_hosts");
    let first = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let other = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let (events, rx) = async_channel::bounded(2);
    let mut handler = HostKey {
        verified_host: Default::default(),
        disconnect: Default::default(),
        host: "test.invalid".into(),
        port: 22,
        path: path.clone(),
        confirmation: None,
        events: Some(events),
        forwarding: None,
    };
    Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let reply = async {
                assert!(matches!(
                    rx.recv().await.unwrap(),
                    LoginEvent::Stage(Stage::HostKey)
                ));
                let LoginEvent::Prompt(Prompt::Host { .. }, answer) = rx.recv().await.unwrap()
                else {
                    panic!("missing host key prompt")
                };
                known_hosts::learn_known_hosts_path("test.invalid", 22, other.public_key(), &path)
                    .unwrap();
                answer.try_send(Answer::Trust).unwrap();
            };
            let (decision, ()) = tokio::join!(handler.check_server_key(first.public_key()), reply);
            assert!(matches!(decision, Err(ConnectError::ChangedKey(_))));
        });
    let saved = known_hosts::known_host_keys_path("test.invalid", 22, path).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].1.key_data(), other.public_key().key_data());
}

impl server::Handler for Demo {
    type Error = russh::Error;
    async fn auth_none(&mut self, user: &str) -> Result<Auth, Self::Error> {
        if user == "anonymous" {
            return Ok(Auth::Accept);
        }
        Ok(Auth::Reject {
            proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])),
            partial_success: false,
        })
    }
    async fn auth_password(&mut self, _: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if password == "demo" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
    async fn auth_publickey(&mut self, _: &str, _: &PublicKey) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }
    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _: &str,
        _: &str,
        response: Option<server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if let Some(mut response) = response {
            return Ok(if response.next().as_deref() == Some(b"1234") {
                Auth::Reject {
                    proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])),
                    partial_success: true,
                }
            } else {
                Auth::reject()
            });
        }
        Ok(Auth::Partial {
            name: "Test".into(),
            instructions: "Confirm".into(),
            prompts: vec![("Code".into(), false)].into(),
        })
    }
}

fn attempt(
    dir: &Path,
    user: &str,
    method: AuthMethod,
    answer: impl FnMut(Prompt) -> Answer + Send + 'static,
) -> Result<(), ConnectError> {
    attempt_with_keys(dir, user, method, vec![], answer)
}

fn attempt_with_keys(
    dir: &Path,
    user: &str,
    method: AuthMethod,
    managed: Vec<ManagedKey>,
    mut answer: impl FnMut(Prompt) -> Answer + Send + 'static,
) -> Result<(), ConnectError> {
    let host = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let config = Arc::new(server::Config {
        keys: vec![host],
        auth_rejection_time: Duration::ZERO,
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let options = Options {
        host: "test.invalid".into(),
        port: 22,
        user: user.into(),
        password: String::new(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    };
    let (events, rx) = async_channel::bounded(4);
    let guide = Guide {
        managed,
        method,
        keys: Vec::new(),
        preferred: None,
        host: options.host.clone(),
        events,
    };
    let reader = std::thread::spawn(move || {
        let mut trust = false;
        while let Ok(event) = rx.recv_blocking() {
            if let LoginEvent::Prompt(prompt, reply) = event {
                if let Prompt::Host {
                    algorithm,
                    fingerprint,
                } = prompt
                {
                    assert_eq!(algorithm, "ssh-ed25519");
                    assert!(fingerprint.starts_with("SHA256:"));
                    assert!(!trust);
                    trust = true;
                    reply.try_send(Answer::Trust).unwrap();
                } else {
                    assert!(trust);
                    reply.try_send(answer(prompt)).unwrap();
                }
            }
        }
        assert!(trust);
    });
    let result = connect_guided(
        options,
        dir.join("known_hosts"),
        Some(guide),
        Transport::default(),
        |client_config, handler| {
            let (server, client) = tokio::io::duplex(128 * 1024);
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, server, Demo).await {
                    let _ = session.await;
                }
            });
            client::connect_stream(client_config, client, handler)
        },
    );
    reader.join().unwrap();
    result.map(|_| ())
}

#[test]
fn automatic_login_asks_for_advertised_password_after_trust() {
    let dir = tempfile::tempdir().unwrap();
    attempt(dir.path(), "user", AuthMethod::Auto, |prompt| {
        assert!(matches!(
            prompt,
            Prompt::Password {
                second_factor: false,
                ..
            }
        ));
        Answer::Secret(Zeroizing::new("demo".into()))
    })
    .unwrap();
}

#[test]
fn name_only_never_falls_back_to_password() {
    let dir = tempfile::tempdir().unwrap();
    let rejected = attempt(dir.path(), "user", AuthMethod::Name, |_| {
        panic!("unexpected prompt")
    });
    assert!(matches!(rejected, Err(ConnectError::Authentication)));
    let dir = tempfile::tempdir().unwrap();
    attempt(dir.path(), "anonymous", AuthMethod::Name, |_| {
        panic!("unexpected prompt")
    })
    .unwrap();
}

#[test]
fn password_follows_challenge_without_a_second_transport() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = false;
    attempt(dir.path(), "mfa", AuthMethod::Interactive, move |prompt| {
        if !state {
            assert!(matches!(prompt, Prompt::Challenge { .. }));
            state = true;
            Answer::Responses(Zeroizing::new(vec!["1234".into()]))
        } else {
            assert!(matches!(
                prompt,
                Prompt::Password {
                    second_factor: true,
                    ..
                }
            ));
            Answer::Secret(Zeroizing::new("demo".into()))
        }
    })
    .unwrap();
}

#[test]
fn application_identity_never_uses_a_temporary_file_or_sends_the_master_to_the_host() {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    let encoded = key
        .encrypt(&mut rand::rng(), "source-key")
        .unwrap()
        .to_openssh(keys::ssh_key::LineEnding::LF)
        .unwrap();
    assert_eq!(key_fingerprint(&encoded), Some(fingerprint.clone()));
    let id = PathBuf::from(format!("{MANAGED_PREFIX}{fingerprint}"));
    let item = ManagedKey {
        id: id.clone(),
        name: "test-key".into(),
        fingerprint: Some(fingerprint),
        unlock: Box::new(move |password| (password == "vault-secret").then(|| encoded.clone())),
    };
    let temp = tempfile::tempdir().unwrap();
    attempt_with_keys(
        temp.path(),
        "user",
        AuthMethod::Key(id),
        vec![item],
        |prompt| match prompt {
            Prompt::UnlockVault(name) => {
                assert_eq!(name, "test-key");
                Answer::Secret(Zeroizing::new("vault-secret".into()))
            }
            Prompt::Passphrase { .. } => Answer::Secret(Zeroizing::new("source-key".into())),
            _ => panic!("unexpected remote password prompt"),
        },
    )
    .unwrap();
}

#[test]
fn encrypted_identity_distinguishes_local_unlock_and_remote_authentication() {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let encrypted = key.encrypt(&mut rand::rng(), "unlock").unwrap();
    let fp = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    for phrase in ["wrong", "unlock"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("id_ed25519");
        encrypted
            .write_openssh_file(&path, keys::ssh_key::LineEnding::LF)
            .unwrap();
        let expected = fp.clone();
        let result = attempt(dir.path(), "user", AuthMethod::Key(path), move |prompt| {
            let Prompt::Passphrase { fingerprint, .. } = prompt else {
                panic!("expected key passphrase")
            };
            assert_eq!(fingerprint.as_ref(), Some(&expected));
            Answer::Secret(Zeroizing::new(phrase.into()))
        });
        if phrase == "unlock" {
            result.unwrap();
        } else {
            assert!(matches!(result, Err(ConnectError::UnlockKey)));
        }
    }
}

#[test]
fn closing_the_view_interrupts_pending_network_work() {
    let (events, rx) = async_channel::bounded(1);
    let guide = Guide {
        managed: Vec::new(),
        method: AuthMethod::Auto,
        keys: Vec::new(),
        preferred: None,
        host: "test.invalid".into(),
        events,
    };
    drop(rx);
    let options = Options {
        host: "test.invalid".into(),
        port: 22,
        user: "demo".into(),
        password: String::new(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    };
    let result = connect_guided(
        options,
        PathBuf::new(),
        Some(guide),
        Transport::default(),
        |_, _| async { panic!("cancelled before contact") },
    );
    assert!(matches!(result, Err(ConnectError::Cancelled)));
}

#[test]
fn identity_files_are_scoped_to_the_literal_host() {
    let dir = tempfile::tempdir().unwrap();
    let config = "Host wrong\n IdentityFile ~/.ssh/other\nHost target\n IdentityFile ~/.ssh/mine\n IdentityFile ~/.ssh/mine\nMatch all\n IdentityFile ~/.ssh/ignored";
    assert_eq!(
        configured(dir.path(), "target", config),
        [dir.path().join(".ssh/mine")]
    );
}

#[tokio::test]
async fn agent_requires_separate_consent_and_can_fail_without_losing_the_session() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for (answer, accept, agent_ok) in [
        (Answer::Skip, false, false),
        (Answer::Trust, false, false),
        (Answer::AddToAgent, true, true),
        (Answer::AddToAgent, true, false),
    ] {
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let fp = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let (client, mut peer) = tokio::io::duplex(8192);
        let (events, rx) = async_channel::unbounded();
        let offer = offer_identity(&events, AgentClient::connect(client).dynamic(), &[], &key);
        let user = async {
            let LoginEvent::Prompt(Prompt::AddToAgent { fingerprint }, reply) =
                rx.recv().await.unwrap()
            else {
                panic!("missing consent");
            };
            assert_eq!(fingerprint, fp);
            assert!(reply.try_send(answer).is_ok());
            if !accept {
                assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
                return;
            }
            let size = peer.read_u32().await.unwrap();
            let mut payload = vec![0; size as usize];
            peer.read_exact(&mut payload).await.unwrap();
            assert_eq!(payload[0], 17); // SSH_AGENTC_ADD_IDENTITY
            peer.write_all(&[0, 0, 0, 1, if agent_ok { 6 } else { 5 }])
                .await
                .unwrap();
            if !agent_ok {
                let LoginEvent::Prompt(Prompt::AgentAddFailed, reply) = rx.recv().await.unwrap()
                else {
                    panic!("missing notice");
                };
                assert!(reply.try_send(Answer::Skip).is_ok());
            }
        };
        let (result, ()) = tokio::join!(offer, user);
        result.unwrap();
    }
}
