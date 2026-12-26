use super::*;

pub(super) struct Native;
impl ProfilePaths for Native {
    fn bookmark_key(path: &str) -> String {
        path.to_owned()
    }

    fn restorable(_: &Path) -> bool {
        true
    }

    fn valid_program(_: &str) -> bool {
        true
    }
}
