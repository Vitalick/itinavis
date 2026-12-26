use super::*;
use crate::invalid;

pub(super) struct Native;

impl LocalNames for Native {
    fn validate(paths: &BTreeSet<&PathBuf>) -> io::Result<()> {
        let mut seen = BTreeSet::new();
        if paths
            .iter()
            .any(|p| !seen.insert(p.to_string_lossy().to_lowercase()))
        {
            return Err(invalid("names collide on Windows"));
        }
        Ok(())
    }
}
