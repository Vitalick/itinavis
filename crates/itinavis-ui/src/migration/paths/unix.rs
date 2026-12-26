use super::*;

pub(super) struct Native;
impl ImportPaths for Native {
    fn local_root(path: &Path) -> bool {
        !path.to_string_lossy().starts_with("//")
    }

    fn directory(meta: &fs::Metadata) -> bool {
        meta.is_dir()
    }
}
