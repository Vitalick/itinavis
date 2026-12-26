use super::*;

impl SearchIndex for Executable {
    fn supports_root(_path: &Path) -> bool {
        false
    }
    fn select(_path: PathBuf) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn run(&self, _scope: &Scope, _scan: &Scan) -> io::Result<String> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn pin_folder(_path: &Path) -> io::Result<Vec<File>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn pin(_path: &Path) -> io::Result<(File, Entry)> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[::core::prelude::v1::test]
fn unavailable_index_cannot_be_selected() {
    assert!(!Executable::supports_root(Path::new("/")));
    assert_eq!(
        Executable::select("es.exe".into()).err().unwrap().kind(),
        io::ErrorKind::Unsupported
    );
}
