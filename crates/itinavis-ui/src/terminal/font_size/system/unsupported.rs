pub(super) struct Platform;
impl super::TerminalFont for Platform {
    fn default_size(&self) -> Option<f64> {
        None
    }
}
