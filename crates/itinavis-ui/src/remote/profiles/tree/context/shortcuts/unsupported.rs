use super::*;
pub(super) struct Unsupported;
impl Shortcut for Unsupported {
    const EXTENSION: Option<&'static str> = None;
    fn write(_: &Path, _: &Link) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
