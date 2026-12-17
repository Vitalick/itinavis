//! Import one name per row and exchange the same format with a text editor.
use super::label;
use std::{
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::Path,
    process::{Command, Stdio},
};

const MAX_BYTES: u64 = 16 << 20;

fn invalid(key: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, label(key))
}

fn check_name(name: &str) -> io::Result<()> {
    if matches!(name, "" | "." | "..")
        || name.contains(['/', '\\', '\0', '\r', '\n'])
        || matches!(name.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
    {
        return Err(invalid("batch.names.invalid"));
    }
    Ok(())
}

pub(super) fn read(path: &Path, count: usize) -> io::Result<Vec<String>> {
    let meta = path.metadata()?;
    if !meta.is_file() {
        return Err(invalid("batch.names.invalid"));
    }
    if meta.len() > MAX_BYTES {
        return Err(invalid("batch.names.size"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid("batch.names.size"));
    }
    // UTF-8 by default, with BOM detection for UTF-8 and both UTF-16 byte orders.
    let (text, _, malformed) = encoding_rs::UTF_8.decode(&bytes);
    if malformed {
        return Err(invalid("batch.names.encoding"));
    }
    if text.lines().count() != count {
        return Err(invalid("batch.names.count"));
    }
    text.lines()
        .map(|name| {
            check_name(name)?;
            Ok(name.to_owned())
        })
        .collect()
}

pub(super) fn edit(program: &Path, names: &[String]) -> io::Result<Vec<String>> {
    if !program.is_absolute()
        || !program.is_file()
        || cfg!(windows)
            && !program
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            label("batch.names.editor_program"),
        ));
    }
    edit_file(names, |path| {
        let status = Command::new(program)
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(io::Error::other(label("batch.names.editor_failed")));
        }
        Ok(())
    })
}

fn edit_file(
    names: &[String],
    run: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<Vec<String>> {
    // Editors can replace the file atomically or create backups next to it.
    // Keep the entire private directory alive until the process exits.
    let mut builder = tempfile::Builder::new();
    builder.prefix("itinavis-");
    #[cfg(unix)]
    {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};
        builder.permissions(Permissions::from_mode(0o700));
    }
    let directory = builder.tempdir()?;
    let path = directory.path().join("names.txt");
    let mut file = BufWriter::new(File::create_new(&path)?);
    let bom = b"\xef\xbb\xbf";
    let mut size = bom.len() as u64;
    file.write_all(bom)?;
    for name in names {
        check_name(name)?;
        size += name.len() as u64 + 2;
        if size > MAX_BYTES {
            return Err(invalid("batch.names.size"));
        }
        file.write_all(name.as_bytes())?;
        file.write_all(b"\r\n")?;
    }
    file.flush()?;
    drop(file);
    run(&path)?;
    if !path.symlink_metadata()?.is_file() {
        return Err(invalid("batch.names.invalid"));
    }
    let result = read(&path, names.len())?;
    directory.close()?;
    if result == names {
        return Err(io::Error::other(label("batch.names.editor_unchanged")));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn decode_boms_and_line_endings_without_trimming_names() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let expected = ["first .txt", " номер 🎨"];
        for text in [
            "first .txt\n номер 🎨",
            "\u{feff}first .txt\r\n номер 🎨\r\n",
        ] {
            fs::write(file.path(), text).unwrap();
            assert_eq!(read(file.path(), 2).unwrap(), expected);
        }
        let text = "\u{feff}first .txt\n номер 🎨\n";
        for encode in [u16::to_le_bytes, u16::to_be_bytes] {
            let bytes: Vec<_> = text.encode_utf16().flat_map(encode).collect();
            fs::write(file.path(), bytes).unwrap();
            assert_eq!(read(file.path(), 2).unwrap(), expected);
        }
    }

    #[test]
    fn reject_invalid_encoding_wrong_count_paths_and_oversized_files() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for bytes in [b"\xff".as_slice(), b"\xfe\xff\x00", b"\xff\xfe\x00\xd8"] {
            fs::write(file.path(), bytes).unwrap();
            assert_eq!(
                read(file.path(), 1).unwrap_err().to_string(),
                label("batch.names.encoding")
            );
        }
        fs::write(file.path(), "a\nb\n").unwrap();
        for count in [1, 3] {
            assert_eq!(
                read(file.path(), count).unwrap_err().to_string(),
                label("batch.names.count")
            );
        }
        for name in [
            "\n", ".", "..", "p/q", r"p\q", "/a", r"C:\b", "C:b", "a\rb", "a\0b",
        ] {
            fs::write(file.path(), name).unwrap();
            assert_eq!(
                read(file.path(), 1).unwrap_err().to_string(),
                label("batch.names.invalid")
            );
        }
        file.as_file().set_len(MAX_BYTES + 1).unwrap();
        assert_eq!(
            read(file.path(), 1).unwrap_err().to_string(),
            label("batch.names.size")
        );
    }

    #[test]
    fn edited_file_can_be_replaced_and_backups_are_cleaned_up() {
        let mut directory = None;
        let names = ["-n".to_string(), "foo & bar".to_string()];
        let result = edit_file(&names, |path| {
            directory = path.parent().map(Path::to_owned);
            assert_eq!(read(path, 2)?, names);
            fs::rename(path, path.with_extension("bak"))?;
            fs::write(path, "one\ntwo")
        })
        .unwrap();
        assert_eq!(result, ["one", "two"]);
        assert!(!directory.unwrap().exists());
    }

    #[test]
    fn failed_or_detached_editor_never_applies_a_list() {
        let names = ["file".to_owned()];
        assert!(edit(Path::new("editor.exe"), &names).is_err());
        assert_eq!(
            edit_file(&names, |_| Ok(())).unwrap_err().to_string(),
            label("batch.names.editor_unchanged")
        );
        let mut temporary = None;
        let failed = edit_file(&names, |path| {
            temporary = Some(path.to_owned());
            Err(io::ErrorKind::Interrupted.into())
        });
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(!temporary.unwrap().exists());
        assert!(edit_file(&["a\nb".to_owned()], |_| panic!("unexpected editor")).is_err());
    }
}
