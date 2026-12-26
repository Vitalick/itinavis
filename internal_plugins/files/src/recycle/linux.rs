use super::*;

impl RecycleBin for SystemTrash {
    fn recycle(path: &Path) -> io::Result<()> {
        let home = home()?;
        let root = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"))
            .join("Trash");

        ensure(&root)?;
        ensure(&root.join("info"))?;
        move_to_trash(path, &root.join("files"), |source, name| {
            use std::{
                io::Write,
                os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
            };
            let mut name = name.to_owned();
            name.push(".trashinfo");
            let info = root.join("info").join(name);
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&info)?;
            let mut encoded = String::new();
            for &byte in source.as_os_str().as_bytes() {
                if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
                    encoded.push(char::from(byte));
                } else {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }
            let date = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
            if let Err(e) = writeln!(file, "[Trash Info]\nPath={encoded}\nDeletionDate={date}")
                .and_then(|_| file.sync_all())
            {
                let _ = fs::remove_file(&info);
                return Err(e);
            }

            Ok(Some(info))
        })
    }
}
