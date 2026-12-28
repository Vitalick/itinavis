use super::{Action, Secret, SystemVault, denied};
use security_framework::passwords::{
    PasswordOptions, delete_generic_password, generic_password, set_generic_password,
};
use security_framework_sys::base::errSecItemNotFound;
use std::io;

pub(super) struct Keychain;

const SERVICE: &str = "Itinavis";

impl SystemVault for Keychain {
    const LABEL: Option<&'static str> = Some("vault.macos");

    fn access(action: Action, tag: &str, payload: Secret) -> io::Result<Option<Secret>> {
        match action {
            Action::Load => generic_password(PasswordOptions::new_generic_password(SERVICE, tag))
                .map(|value| Some(Secret::new(value))),
            Action::Store => set_generic_password(SERVICE, tag, &payload).map(|_| None),
            Action::Remove => delete_generic_password(SERVICE, tag).map(|_| None),
            Action::Change => return Err(denied()),
        }
        .map_err(|error| {
            if error.code() == errSecItemNotFound {
                io::ErrorKind::NotFound.into()
            } else {
                denied()
            }
        })
    }
}

#[test]
#[ignore = "Run alone. Creates a temporary Keychain item readable only by /usr/bin/security"]
fn restricted_keychain_item_is_not_a_missing_password() {
    use security_framework::os::macos::keychain::SecKeychain;
    use std::process::Command;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("restricted.vault");
    let tag = super::system_tag(&path);
    let security = |action: &str| {
        let mut command = Command::new("/usr/bin/security");
        command.args([action, "-s", SERVICE, "-a", &tag]);
        command
    };
    // Suppress prompts in this test process without locking the user's keychain.
    let _guard = SecKeychain::disable_user_interaction().unwrap();
    let created = security("add-generic-password")
        .args(["-T", "/usr/bin/security", "-w", "temporary test value"])
        .status()
        .unwrap();
    assert!(created.success());
    let result = Keychain::run(Action::Load, &path, Secret::default());
    let deleted = security("delete-generic-password").output().unwrap();
    assert!(deleted.status.success());
    assert!(matches!(result, Err(error) if error.kind() == io::ErrorKind::PermissionDenied));
    assert!(!path.exists());
}
