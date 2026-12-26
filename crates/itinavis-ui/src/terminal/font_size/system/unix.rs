pub(super) struct Platform;

impl super::TerminalFont for Platform {
    const FAMILY: &'static str = "monospace";
}
