//! Storage for Itinavis preferences, connection profiles and folder bookmarks.

pub mod bookmarks;

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Return a file location under the current user's Itinavis configuration directory.
///
/// # Errors
/// Returns an error if the directory is unavailable or the name is not a single file name.
pub fn config_file(name: &str) -> io::Result<PathBuf> {
    if Path::new(name).file_name() != Some(name.as_ref()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = dirs::config_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("Itinavis").join(name))
}

/// Read a JSON configuration file, using the default only for a missing file.
///
/// # Errors
/// Returns file access errors and errors decoding the saved value.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}

/// Serialize a value before replacing its configuration file.
///
/// # Errors
/// Returns serialization or [file replacement](write_config) errors.
pub fn write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    write_config(path, &serde_json::to_vec_pretty(value)?)
}

/// Write and sync a temporary file before replacing the destination in the same directory.
///
/// # Errors
/// Returns an error if the directory, temporary file or replacement cannot be created.
pub fn write_config(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_distinguishes_a_missing_file_from_corrupt_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/list.json");
        assert!(read_json::<Vec<String>>(&path).unwrap().is_empty());
        write_json(&path, &["first"]).unwrap();
        write_json(&path, &["сервер"]).unwrap();
        assert_eq!(read_json::<Vec<String>>(&path).unwrap(), ["сервер"]);
        fs::write(&path, "[").unwrap();
        assert!(read_json::<Vec<String>>(&path).is_err());
    }

    #[test]
    fn encoding_errors_preserve_the_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("appearance");
        write_config(&path, b"en\ndark").unwrap();
        let invalid_keys = std::collections::BTreeMap::from([((1, 2), 3)]);
        assert!(write_json(&path, &invalid_keys).is_err());
        assert_eq!(fs::read(path).unwrap(), b"en\ndark");
        assert!(config_file("../other.json").is_err());
    }
}
