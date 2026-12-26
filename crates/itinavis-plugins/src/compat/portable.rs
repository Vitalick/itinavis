use super::{PluginHost, resolve_regular};
use std::path::{Path, PathBuf};

pub(crate) struct Host;

impl PluginHost for Host {
    const SUPPORTS_COMPAT: bool = false;

    fn resolve_program(path: &Path, program: &mut PathBuf) -> Result<(), &'static str> {
        resolve_regular(path, program)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if program
                .metadata()
                .map_err(|_| "invalid")?
                .permissions()
                .mode()
                & 0o111
                == 0
            {
                return Err("invalid");
            }
        }
        Ok(())
    }
}
