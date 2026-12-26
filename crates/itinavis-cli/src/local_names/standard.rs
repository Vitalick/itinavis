use super::*;

pub(super) struct Native;

impl LocalNames for Native {
    fn validate(_: &BTreeSet<&PathBuf>) -> io::Result<()> {
        Ok(())
    }
}
