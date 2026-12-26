use super::*;

pub(in crate::batch) struct Native;
impl RenamePlatform for Native {
    const FOLD_CASE: bool = true;

    fn name_length(value: &str) -> usize {
        value.encode_utf16().count()
    }

    fn accepts_editor(program: &Path) -> bool {
        program
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    }

    fn editor_directory() -> io::Result<tempfile::TempDir> {
        tempfile::Builder::new().prefix("itinavis-").tempdir()
    }
}
