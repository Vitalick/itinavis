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
