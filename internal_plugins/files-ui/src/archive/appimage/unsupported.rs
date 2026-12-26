use super::*;

pub(in crate::archive) struct Image;

impl AppImage for Image {
    const SUPPORTED: bool = false;

    fn mount(_: File, _: &mut Index) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn open_member(&self, _: usize, _: u64) -> io::Result<Box<dyn Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
