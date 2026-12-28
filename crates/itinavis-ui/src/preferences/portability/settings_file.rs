use super::{Backup, Zeroizing};
use crate::remote::SettingsFileProtection as Protection;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::digest::{self, Digest};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

type Bytes = Zeroizing<Vec<u8>>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    format: &'a str,
    encrypted: &'a str,
}

pub(super) struct SettingsFile {
    data: Bytes,
    original: Digest,
    pub(super) protected: bool,
}

// Bound the JSON wrapper as well as the decoded archive. Base64 adds one
// character per three bytes and the remainder covers the vault and JSON headers.
fn read_bytes(path: &Path) -> io::Result<Bytes> {
    const LIMIT: usize = Protection::MAX_SIZE.div_ceil(3) * 4 + 1024;
    let mut bytes = Bytes::default();
    File::open(path)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

impl SettingsFile {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let bytes = read_bytes(path)?;
        let original = digest::digest(&digest::SHA256, &bytes);
        if let Ok(envelope) = serde_json::from_slice::<Envelope>(&bytes) {
            if envelope.format != Protection::FORMAT {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let data = STANDARD
                .decode(envelope.encrypted)
                .map_err(|_| io::ErrorKind::InvalidData)?;
            return Ok(Self {
                data: Bytes::new(data),
                original,
                protected: true,
            });
        }
        if bytes.len() > Protection::MAX_SIZE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        Ok(Self {
            data: bytes,
            original,
            protected: false,
        })
    }

    fn encode(data: Bytes, password: Option<&str>) -> io::Result<Bytes> {
        if data.len() > Protection::MAX_SIZE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let Some(password) = password else {
            return Ok(data);
        };
        let ciphertext = Protection::encrypt(password, data)?;
        let envelope = Envelope {
            format: Protection::FORMAT,
            encrypted: &STANDARD.encode(ciphertext),
        };
        Ok(Bytes::new(serde_json::to_vec_pretty(&envelope)?))
    }

    pub(super) fn write(path: &Path, data: Bytes, password: Option<&str>) -> io::Result<()> {
        itinavis_config::write_config(path, &Self::encode(data, password)?)
    }

    fn plaintext(&self, password: &str) -> io::Result<Bytes> {
        if self.protected {
            Protection::decrypt(password, self.data.clone())
                .map_err(|_| io::ErrorKind::InvalidInput.into())
        } else {
            Ok(self.data.clone())
        }
    }

    pub(super) fn open(&self, password: &str) -> io::Result<Backup> {
        if self.protected {
            Backup::parse(&self.plaintext(password)?)
        } else {
            Backup::parse(&self.data)
        }
    }

    pub(super) fn change_password(
        &self,
        path: &Path,
        current: &str,
        next: Option<&str>,
    ) -> io::Result<()> {
        let original = self.original;
        let data = self.plaintext(current)?;
        // Validate the archive, but preserve even legacy files byte for byte.
        Backup::parse(&data)?;
        let replacement = Self::encode(data, next)?;
        if digest::digest(&digest::SHA256, &read_bytes(path)?).as_ref() != original.as_ref() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        itinavis_config::write_config(path, &replacement)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Settings, preferences::portability::Part};
    use std::fs;

    #[test]
    fn setting_changing_and_removing_a_password_preserves_the_original_json() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let original = br#"{ "format":"itinavis-preferences-v2", "preferences":{"buttons":true} }"#;
        fs::write(&path, original).unwrap();
        let plain = SettingsFile::read(&path).unwrap();
        assert!(plain.change_password(&path, "", Some("short")).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        plain
            .change_password(&path, "", Some("first password"))
            .unwrap();
        let encrypted = fs::read_to_string(&path).unwrap();
        assert!(!encrypted.contains("buttons") && !encrypted.contains("first password"));
        let file = SettingsFile::read(&path).unwrap();
        assert!(file.protected);
        assert!(file.change_password(&path, "wrong", None).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), encrypted);
        file.change_password(&path, "first password", Some("другой пароль"))
            .unwrap();
        let file = SettingsFile::read(&path).unwrap();
        assert!(file.open("first password").is_err());
        assert!(
            file.open("другой пароль")
                .unwrap()
                .contains(Part::Interface)
        );
        file.change_password(&path, "другой пароль", None).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn damaged_or_replaced_archives_are_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let backup = Backup::new(&Settings::default(), &[Part::Panes].into(), None).unwrap();
        let password = "test password";
        backup.export(&path, Some(password)).unwrap();
        let original = SettingsFile::read(&path).unwrap();
        let mut modified =
            serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        let mut data = STANDARD
            .decode(modified["encrypted"].as_str().unwrap())
            .unwrap();
        *data.last_mut().unwrap() ^= 1;
        modified["encrypted"] = STANDARD.encode(data).into();
        let changed = serde_json::to_vec(&modified).unwrap();
        fs::write(&path, &changed).unwrap();
        let damaged = SettingsFile::read(&path).unwrap();
        assert!(damaged.change_password(&path, password, None).is_err());
        assert_eq!(
            original
                .change_password(&path, password, None)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), changed);
    }
}
