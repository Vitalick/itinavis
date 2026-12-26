use super::*;

pub(super) struct Native;
pub(super) struct Receipt;

impl Elevation for Native {
    type Receipt = Receipt;
    const SUPPORTED: bool = false;

    fn elevated() -> bool {
        false
    }

    fn incoming() -> io::Result<Option<(Desktop, Self::Receipt)>> {
        Ok(None)
    }

    fn ready(_: Self::Receipt) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn cancelled(_: &io::Error) -> bool {
        false
    }

    fn relaunch(_: &Window, _: Desktop) -> impl Future<Output = io::Result<()>> + Send + 'static {
        std::future::ready(Err(io::ErrorKind::Unsupported.into()))
    }
}
