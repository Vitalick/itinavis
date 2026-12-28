use super::*;
use crate::{create_config, read_json, read_text, read_text_limited, write_config, write_json};

const PASS: &str = "first пароль";
const NEXT: &str = "second пароль";

fn forget(profile: &Protection) {
    SESSIONS.lock().unwrap().remove(&profile.root);
}

#[test]
fn existing_and_future_working_settings_follow_password_until_removed() {
    let temp = tempfile::tempdir().unwrap();
    let file = |name: &str| temp.path().join(name);
    let path = file("ssh-profiles.json");
    let profile = Protection::for_settings(&path).unwrap();
    assert!(!profile.required().unwrap());
    for name in FILES {
        if *name != "window.json" {
            write_json(&file(name), &["private-host.internal"]).unwrap();
        }
    }
    for name in ["export.json", "ssh-identities.vault", "unrelated"] {
        fs::write(file(name), "original").unwrap();
    }
    assert!(profile.change_password("", Some("short")).is_err());
    assert!(!profile.required().unwrap());
    profile.change_password("", Some(PASS)).unwrap();
    assert!(profile.required().unwrap());
    for name in ["export.json", "ssh-identities.vault", "unrelated"] {
        assert_eq!(fs::read(file(name)).unwrap(), b"original");
    }
    create_config(&file("window.json"), b"new").unwrap();
    assert!(create_config(&file("window.json"), b"again").is_err());
    assert!(read_text_limited(&file("window.json"), 2).is_err());
    assert_eq!(read_text_limited(&file("window.json"), 3).unwrap(), "new");
    for name in FILES {
        let bytes = fs::read(file(name)).unwrap();
        assert!(bytes.starts_with(cipher::MAGIC), "{name}");
        assert!(!String::from_utf8_lossy(&bytes).contains("private-host"));
    }
    forget(&profile);
    let stored = fs::read(&path).unwrap();
    assert!(profile.unlock("wrong").is_err());
    assert!(read_text(&path).is_err());
    assert!(write_config(&path, b"default").is_err());
    assert_eq!(fs::read(&path).unwrap(), stored);
    profile.unlock(PASS).unwrap();
    assert_eq!(
        read_json::<Vec<String>>(&path).unwrap(),
        ["private-host.internal"]
    );
    write_json(&path, &["updated"]).unwrap();
    assert!(encrypted(&path).unwrap());
    profile.change_password(PASS, Some(NEXT)).unwrap();
    forget(&profile);
    assert!(profile.unlock(PASS).is_err());
    profile.unlock(NEXT).unwrap();
    assert_eq!(read_json::<Vec<String>>(&path).unwrap(), ["updated"]);
    assert!(profile.change_password("wrong", None).is_err());
    profile.change_password(NEXT, None).unwrap();
    assert!(!profile.required().unwrap());
    assert_eq!(fs::read(file("window.json")).unwrap(), b"new");
    assert!(fs::read_to_string(path).unwrap().contains("updated"));
}

#[test]
fn swapped_damaged_and_orphaned_settings_fail_closed() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("appearance");
    let other = temp.path().join("bookmarks.json");
    let profile = Protection::for_settings(&path).unwrap();
    write_config(&path, b"example").unwrap();
    profile.change_password("", Some(PASS)).unwrap();
    let mut data = fs::read(&path).unwrap();
    fs::write(&other, &data).unwrap();
    assert!(read_text(&other).is_err());
    *data.last_mut().unwrap() ^= 1;
    fs::write(&path, &data).unwrap();
    assert!(read_text(&path).is_err());
    assert!(profile.change_password(PASS, None).is_err());
    assert!(profile.required().unwrap());
    fs::remove_file(temp.path().join(MARKER)).unwrap();
    assert!(write_config(&path, b"overwrite").is_err());
    forget(&profile);
    assert!(profile.required().is_err());
    assert!(write_config(&path, b"overwrite").is_err());
    assert_eq!(fs::read(path).unwrap(), data);
}

#[test]
fn password_resumes_each_interrupted_conversion() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("appearance");
    let second = temp.path().join("workspace.json");
    let marker = temp.path().join(MARKER);
    let profile = Protection::for_settings(&first).unwrap();
    let key = cipher::generate().unwrap();
    fs::write(
        &first,
        cipher::encrypt(&key, "appearance", b"theme").unwrap(),
    )
    .unwrap();
    fs::write(&second, b"tab").unwrap();
    fs::write(&marker, cipher::wrap(PASS, Phase::Enabling, &key).unwrap()).unwrap();
    profile.unlock(PASS).unwrap();
    assert!(encrypted(&second).unwrap());
    assert_eq!(read_text(&first).unwrap(), "theme");
    fs::write(&marker, cipher::wrap(PASS, Phase::Removing, &key).unwrap()).unwrap();
    assert!(write_config(&second, b"stale process").is_err());
    forget(&profile);
    fs::write(&first, b"theme").unwrap();
    profile.unlock(PASS).unwrap();
    assert!(!profile.required().unwrap());
    assert_eq!(fs::read(second).unwrap(), b"tab");
    assert_eq!(fs::read(first).unwrap(), b"theme");
}
