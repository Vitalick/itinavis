use super::{File, Index, Read, io};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::Image;
#[cfg(not(target_os = "linux"))]
mod unsupported;
#[cfg(not(target_os = "linux"))]
pub(super) use unsupported::Image;

pub(super) trait AppImage: Sized {
    const SUPPORTED: bool;
    fn mount(file: File, index: &mut Index) -> io::Result<Self>;
    fn open_member(&self, index: usize, size: u64) -> io::Result<Box<dyn Read + Send>>;
}

#[test]
fn extension_detection_tracks_reader_support() {
    assert_eq!(
        super::app_image(std::path::Path::new("x.AppImage")),
        Image::SUPPORTED
    );
    assert!(!super::app_image(std::path::Path::new("x.zip")));
}

#[cfg(target_os = "linux")]
#[test]
fn browse_data_without_executing_a_runtime() {
    use std::{io::Cursor, path::Path};
    let mut data = vec![0; 128];
    data[..11].copy_from_slice(b"\x7fELF\x02\x01\x01\x00AI\x02");
    data[40] = 64;
    data[58] = 64;
    data[60] = 1;
    let mut squash = backhand::FilesystemWriter::default();
    squash
        .push_file(&b"test"[..], "AppRun", Default::default())
        .unwrap();
    let mut image = Cursor::new(Vec::new());
    squash.write(&mut image).unwrap();
    data.extend(image.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("example.AppImage");
    std::fs::write(&path, data).unwrap();
    let mount = super::open(&path, None).unwrap();
    let file = mount.source.open(Path::new("/AppRun")).unwrap();
    assert_eq!(std::io::read_to_string(file).unwrap(), "test");
}
