include!("../register.rs");

#[cfg(windows)]
mod worker {
    use itinavis_compat::{archive, content, filesystem};
    use std::{
        ffi::OsString,
        io::{self, Read, Write},
        os::windows::ffi::OsStringExt,
        path::PathBuf,
    };

    fn run(path: PathBuf) -> io::Result<()> {
        let mut request = Vec::new();
        io::stdin().lock().take(65537).read_to_end(&mut request)?;
        if request.len() > 65536 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let request = serde_json::from_slice(&request)?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let data = match ext.as_str() {
            "wcx" | "wcx64" => archive::invoke(&path, &request),
            "wfx" | "wfx64" => filesystem::invoke(&path, &request),
            "wdx" | "wdx64" => content::invoke(&path, &request),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }?;
        let mut output = io::stdout().lock();
        output.write_all(&data)?;
        output.flush()
    }

    /// # Safety
    /// The caller lends a valid absolute library path with len UTF-16 units.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn itinavis_compat_v1(path: *const u16, len: usize) -> u8 {
        if path.is_null() || !(1..=32767).contains(&len) {
            return 2;
        }
        // SAFETY: the host retains the complete path until we return.
        let path = PathBuf::from(OsString::from_wide(unsafe {
            std::slice::from_raw_parts(path, len)
        }));
        if !path.is_absolute() {
            return 2;
        }
        match std::panic::catch_unwind(|| run(path)) {
            Ok(Ok(())) => 0,
            Ok(Err(e)) => match e.kind() {
                io::ErrorKind::Unsupported => 4,
                io::ErrorKind::PermissionDenied => 5,
                io::ErrorKind::FileTooLarge => 6,
                io::ErrorKind::NotFound => 7,
                _ => 8,
            },
            Err(_) => 9,
        }
    }
}
