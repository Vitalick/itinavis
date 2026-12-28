use super::{Action, Secret, SystemVault};
use std::io;

pub(super) struct Unsupported;

impl SystemVault for Unsupported {
    const LABEL: Option<&'static str> = None;

    fn access(_: Action, _: &str, _: Secret) -> io::Result<Option<Secret>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
