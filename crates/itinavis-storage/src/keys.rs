//! Virtual paths are a reversible projection. They are never used as local paths.
//! Reserve '~' for encoded names, disambiguating prefixes and slash objects.
use std::{
    ffi::OsStr,
    fmt::Write,
    io,
    path::{Component, Path},
};

pub(super) fn encode(value: &str) -> String {
    if !value.is_empty()
        && !value.contains(['~', '\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        && !value.ends_with(['.', ' '])
        && !value.chars().any(char::is_control)
        && itinavis_files::child_path(Path::new("/"), OsStr::new(value)).is_ok()
    {
        return value.to_owned();
    }
    let mut name = String::from("~x");
    for byte in value.as_bytes() {
        write!(name, "{byte:02x}").unwrap();
    }
    name
}

pub(super) fn decode(name: &str) -> io::Result<String> {
    let name = name.strip_suffix("~p").unwrap_or(name);
    let value = if let Some(hex) = name.strip_prefix("~x") {
        let mut bytes = vec![0; hex.len() / 2];
        for (pair, slot) in hex.as_bytes().as_chunks::<2>().0.iter().zip(&mut bytes) {
            let pair = std::str::from_utf8(pair).map_err(|_| io::ErrorKind::InvalidInput)?;
            *slot = u8::from_str_radix(pair, 16).map_err(|_| io::ErrorKind::InvalidInput)?;
        }
        String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidInput)?
    } else {
        name.to_owned()
    };
    if value.contains(['/', '\0']) || encode(&value) != name {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(value)
}

pub(super) fn key(prefix: &str, path: &Path, folder: bool) -> io::Result<String> {
    let mut key = prefix.to_owned();
    let mut components = path.components().peekable();
    if components.next() != Some(Component::RootDir) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut has_part = false;
    while let Some(c) = components.next() {
        let Component::Normal(value) = c else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let name = value.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        let last = components.peek().is_none();
        if name == "~self" && last && !folder && !key.is_empty() {
            return Ok(key);
        }
        if last && !folder && name.ends_with("~p") {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        key.push_str(&decode(name)?);
        if folder || !last {
            key.push('/');
        }
        has_part = true;
    }
    if (!has_part && !folder) || key.len() > 1024 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_key_round_trips_without_local_path_semantics() {
        let raw = "a//./../x\\z/1 % +/~self/雪/aux/α.";
        let mut path = Path::new("/").to_owned();
        for part in raw.split('/') {
            path.push(encode(part));
        }
        assert_eq!(
            key("project/", &path, false).unwrap(),
            format!("project/{raw}")
        );
        assert_eq!(key("", &path, true).unwrap(), format!("{raw}/"));
        assert_eq!(key("", Path::new("/a~p/~self"), false).unwrap(), "a/");
        assert!(key("root/", Path::new("/../secret"), false).is_err());
        assert!(key("root/", Path::new("other"), false).is_err());
        assert!(decode("~x2f").is_err());
        assert!(decode("~x61").is_err());
        assert_ne!(encode("~x"), encode(""));
    }
}
