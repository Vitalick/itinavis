use super::{Cow, ExportPath, NativePath, Path, PathBuf, io};

impl ExportPath for NativePath {
    fn encode(path: &Path) -> Cow<'_, [u8]> {
        use std::os::windows::ffi::OsStrExt;
        Cow::Owned(
            path.as_os_str()
                .encode_wide()
                .flat_map(u16::to_le_bytes)
                .collect(),
        )
    }

    fn decode(bytes: &[u8]) -> io::Result<PathBuf> {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        let (units, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let wide = units
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect::<Vec<_>>();
        Ok(OsString::from_wide(&wide).into())
    }
}

#[test]
fn utf16_requires_complete_little_endian_units() {
    assert_eq!(NativePath::encode(Path::new("A")).as_ref(), b"A\0");
    assert_eq!(
        NativePath::decode(&[65]).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}
