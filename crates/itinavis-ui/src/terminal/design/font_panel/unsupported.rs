use super::*;
pub(crate) struct Platform;
impl FontPanel for Platform {
    const AVAILABLE: bool = false;
    fn show(_: &Design, _: Sender<Choice>) -> Option<Self> {
        None
    }
}
