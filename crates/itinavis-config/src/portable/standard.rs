use super::*;

pub(super) struct Native;

impl PortableProfile for Native {
    fn directory(exe: &Path) -> io::Result<PathBuf> {
        beside_launcher(exe)
    }
}
