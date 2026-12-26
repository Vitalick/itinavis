use super::{Action, Secret, SystemVault};
use std::{io, path::Path};

pub(super) struct Unsupported;

impl SystemVault for Unsupported {
    const LABEL: Option<&'static str> = None;

    fn run(_: Action, _: &Path, _: Secret) -> io::Result<Option<Secret>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn forget_login(_: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
