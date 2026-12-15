//! Run only against the disposable loopback fixture in Test-OpenSSH.ps1.
use super::*;
use std::{env, io::Read};

fn fixture() -> Options {
    let path = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(path.join("known_hosts").is_file());
    itinavis_config::set_workspace(path).unwrap();
    let host = env::var("ITINAVIS_TEST_SSH_HOST").unwrap();
    assert_eq!(host, "127.0.0.1");
    Options {
        host,
        port: env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap(),
        user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        password: env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    }
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1"]
fn roundtrip() {
    let mut options = fixture();
    let pass = Zeroizing::new(std::mem::take(&mut options.password));
    let (events, rx) = async_channel::unbounded();
    let guide = Guide {
        managed: Vec::new(),
        method: AuthMethod::Password,
        host: options.host.clone(),
        keys: Vec::new(),
        preferred: None,
        events,
    };
    let login = std::thread::spawn(move || Connection::open_guided(options, None, Some(guide)));
    let mut accepted = false;
    while let Ok(event) = rx.recv_blocking() {
        match event {
            LoginEvent::Prompt(Prompt::Password { .. }, response) => {
                assert!(response.send_blocking(Answer::Secret(pass.clone())).is_ok())
            }
            LoginEvent::Prompt(..) => panic!("unexpected prompt on pinned server"),
            LoginEvent::Accepted(..) => accepted = true,
            _ => {}
        }
    }
    let ssh = login.join().unwrap().unwrap();
    assert!(accepted && !ssh.is_closed());
    let result = ssh
        .execute("printf Itinavis", Duration::from_secs(5))
        .unwrap();
    assert_eq!(result.stdout, b"Itinavis");
    assert_eq!(result.status, 0);
    let src = ssh.files().unwrap();
    let dst = ssh.files().unwrap();
    drop(ssh);
    let name = src.path.join("sdk-проба.bin");
    let other = dst.path.join("sdk-copy.bin");
    let bytes = (0..=255u8)
        .cycle()
        .take(2 * 1024 * 1024 + 57)
        .collect::<Vec<_>>();
    src.source.write_new(&name, &mut bytes.as_slice()).unwrap();
    let mut progress = 0;
    assert!(
        dst.source
            .copy_from_session(src.source.as_ref(), &name, &other, &mut |n| {
                progress += n;
                Ok(())
            })
            .unwrap()
    );
    assert_eq!(progress, bytes.len() as u64);
    let mut received = Vec::new();
    dst.source
        .open(&other)
        .unwrap()
        .read_to_end(&mut received)
        .unwrap();
    assert!(received == bytes);
    dst.source
        .remove(&other, itinavis_files::Kind::File)
        .unwrap();
    src.source
        .remove(&name, itinavis_files::Kind::File)
        .unwrap();
}
#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 -WithSudo"]
fn sudo() {
    let options = fixture();
    let pass = Zeroizing::new(options.password.clone());
    let ssh = Connection::open(options).unwrap();
    let ordinary = ssh.files().unwrap();
    let path = Path::new("/var/lib/itinavis-sftp-fixture");
    let elevated = match (
        env::var("ITINAVIS_TEST_SFTP_SUDO").unwrap().as_str(),
        ssh.request_sudo_files(),
    ) {
        // sudo may ask for authentication before disclosing its policy.
        // Neither immediate refusal nor a challenge may yield a root handle.
        ("denied", result) => {
            match result {
                Err(ConnectError::SudoUnavailable) => {}
                Ok(SudoAccess::Password(prompt)) => {
                    assert!(matches!(prompt(&pass), Err(ConnectError::SudoDenied)));
                }
                Err(e) => panic!("unexpected denial error: {e:?}"),
                Ok(SudoAccess::Ready(_)) => panic!("access without authorization"),
            }
            assert!(!ordinary.source.is_elevated());
            assert!(ordinary.source.list(path).is_err());
            return;
        }
        ("allowed", Ok(SudoAccess::Ready(files))) => files,
        ("password", Ok(SudoAccess::Password(prompt))) => {
            assert!(matches!(prompt("wrong"), Err(ConnectError::SudoDenied)));
            assert!(ordinary.source.list(path).is_err());
            let SudoAccess::Password(retry) = ssh.request_sudo_files().unwrap() else {
                panic!("unexpected privileged access after refused answer")
            };
            retry(&pass).unwrap()
        }
        (policy, Err(e)) => panic!("unexpected error under {policy}: {e:?}"),
        (policy, Ok(_)) => panic!("unexpected SSH response under {policy}"),
    };
    assert!(elevated.source.is_elevated());
    assert!(elevated.source.list(path).is_ok());
    assert!(!ordinary.source.is_elevated());
    assert!(ordinary.source.list(path).is_err());
}
