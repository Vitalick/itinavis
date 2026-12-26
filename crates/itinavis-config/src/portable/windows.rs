use super::*;

pub(super) struct Native;

impl PortableProfile for Native {
    fn directory(exe: &Path) -> io::Result<PathBuf> {
        beside_launcher(exe)
    }

    fn automatic_workspace() -> io::Result<Option<PathBuf>> {
        Ok(portable_root(&Self::executable()?).map(|root| root.join("data")))
    }

    fn valid_plugin_tail(tail: &Path) -> bool {
        !tail.as_os_str().as_encoded_bytes().contains(&b':')
    }

    fn plugin_executable(path: PathBuf) -> PathBuf {
        if path.extension().is_none() {
            path.with_extension("exe")
        } else {
            path
        }
    }
}
