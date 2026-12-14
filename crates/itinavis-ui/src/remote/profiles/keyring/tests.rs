use super::{read, remove, save};
#[test]
fn encrypted_identity_copy_survives_removal_of_the_source_and_rejects_tampering() {
    use ssh_key::{Algorithm, LineEnding, PrivateKey};
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("selected");
    let store = temp.path().join("keys.vault");
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let encoded = key.to_openssh(LineEnding::LF).unwrap();
    std::fs::write(&source, encoded.as_bytes()).unwrap();
    let pass = "test-master";
    save(&store, &source, "test".into(), pass).unwrap();
    assert!(matches!(
        save(&store, &source, "duplicate".into(), pass),
        Err("keyring_duplicate")
    ));
    let sealed = std::fs::read_to_string(&store).unwrap();
    assert!(!sealed.contains("PRIVATE KEY") && !sealed.contains(pass));
    std::fs::remove_file(&source).unwrap();
    let mut entry = read(&store).unwrap().pop().unwrap();
    assert!(
        entry
            .unlock(pass)
            .is_some_and(|s| s.as_str() == encoded.as_str())
    );
    assert!(entry.unlock("wrong").is_none());
    entry.name = "tampered".into();
    assert!(entry.unlock(pass).is_none());
    assert!(remove(&store, &entry.id()).unwrap().is_empty());
    assert!(read(&store).unwrap().is_empty());
}
