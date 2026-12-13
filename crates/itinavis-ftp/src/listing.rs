use super::malformed;
use itinavis_files::{Entry, Kind, child_path};
use std::{collections::BTreeSet, io, path::Path};

pub(super) fn entries(folder: &Path, method: &str, bytes: &[u8]) -> io::Result<Vec<Entry>> {
    if !bytes.is_empty() && !bytes.ends_with(b"\n") {
        return Err(malformed());
    }
    let mut names = BTreeSet::new();
    let mut entries = vec![];
    for line in std::str::from_utf8(bytes).map_err(|_| malformed())?.lines() {
        let item = match method {
            "MLSD" => mlsd(folder, line)?,
            "LIST" => list(folder, line)?,
            "NLST" => Some(build(folder, line, Kind::Other, None)?),
            _ => return Err(malformed()),
        };
        if let Some(item) = item {
            if !names.insert(item.path.clone()) {
                return Err(malformed());
            }
            entries.push(item);
        }
    }
    Ok(entries)
}

fn build(folder: &Path, name: &str, kind: Kind, size: Option<u64>) -> io::Result<Entry> {
    if name.chars().any(char::is_control) || name.contains(['/', '\\']) {
        return Err(malformed());
    }
    Ok(Entry::posix(child_path(folder, name.as_ref())?, kind, size))
}

fn mlsd(folder: &Path, line: &str) -> io::Result<Option<Entry>> {
    let (facts, name) = line.split_once(' ').ok_or_else(malformed)?;
    let mut kind = None;
    let mut size = None;
    let mut time = None;
    let mut seen = BTreeSet::new();
    for fact in facts.strip_suffix(';').ok_or_else(malformed)?.split(';') {
        let (key, value) = fact.split_once('=').ok_or_else(malformed)?;
        let key = key.to_ascii_lowercase();
        if key.is_empty() || !seen.insert(key.clone()) {
            return Err(malformed());
        }
        match key.as_str() {
            "type" => {
                kind = Some(match value.to_ascii_lowercase().as_str() {
                    "file" => Kind::File,
                    "dir" => Kind::Folder,
                    "cdir" | "pdir" => return Ok(None),
                    _ => Kind::Other,
                })
            }
            "size" => size = Some(value.parse().map_err(|_| malformed())?),
            "modify" => {
                time = Some(
                    chrono::NaiveDateTime::parse_from_str(value, "%Y%m%d%H%M%S%.f")
                        .map_err(|_| malformed())?
                        .and_utc()
                        .into(),
                )
            }
            _ => {}
        }
    }
    let kind = kind.ok_or_else(malformed)?;
    let mut entry = build(
        folder,
        name,
        kind,
        if kind == Kind::File { size } else { None },
    )?;
    entry.metadata.modified = time;
    Ok(Some(entry))
}

fn token<'a>(line: &mut &'a str) -> io::Result<&'a str> {
    let (first, rest) = line
        .trim_start()
        .split_once(char::is_whitespace)
        .ok_or_else(malformed)?;
    *line = rest;
    Ok(first)
}

fn list(folder: &Path, mut line: &str) -> io::Result<Option<Entry>> {
    if line
        .strip_prefix("total ")
        .is_some_and(|s| s.parse::<u64>().is_ok())
    {
        return Ok(None);
    }
    let mode = token(&mut line)?;
    let (kind, size) = if mode.len() >= 10 && mode.starts_with(['d', '-', 'l']) {
        for _ in 0..3 {
            token(&mut line)?;
        }
        let size = token(&mut line)?.parse().map_err(|_| malformed())?;
        for _ in 0..3 {
            token(&mut line)?;
        }
        match mode.as_bytes()[0] {
            b'd' => (Kind::Folder, None),
            b'-' => (Kind::File, Some(size)),
            _ => {
                if let Some((name, _)) = line.split_once(" -> ") {
                    line = name;
                }
                (Kind::Other, None)
            }
        }
    } else {
        if !matches!(mode.len(), 8 | 10)
            || !mode.bytes().all(|c| c.is_ascii_digit() || c == b'-')
            || !token(&mut line)?.contains(':')
        {
            return Err(malformed());
        }
        let size = token(&mut line)?;
        if size.eq_ignore_ascii_case("<DIR>") {
            (Kind::Folder, None)
        } else {
            (Kind::File, Some(size.parse().map_err(|_| malformed())?))
        }
    };
    let name = line.trim_start();
    if matches!(name, "." | "..") {
        return Ok(None);
    }
    Ok(Some(build(folder, name, kind, size)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn types_are_explicit_and_untrusted_names_fail() {
        let root = Path::new("/");
        let files=entries(root,"MLSD",b"type=cdir; .\r\ntype=dir; abc\r\ntype=file;Size=3;modify=20261220130102.123; a b\r\ntype=OS.unix=slink; link\r\n").unwrap();
        assert_eq!(files.len(), 3);
        assert!(files[1].metadata.modified.is_some());
        assert_eq!(files[1].size, Some(3));
        assert_eq!(files[2].kind, Kind::Other);
        let fallback = entries(
            root,
            "LIST",
            b"-rw-r--r-- 1 user group 26 Feb 10 2026 a b\r\n02-12-24  10:37AM   <DIR>  archive\r\n",
        )
        .unwrap();
        assert_eq!(fallback[0].size, Some(26));
        assert_eq!(fallback[1].kind, Kind::Folder);
        assert_eq!(
            entries(root, "NLST", b"unknown\r\n").unwrap()[0].kind,
            Kind::Other
        );
        for bad in [
            "type=file; ../a\r\n",
            "type=file; .\r\n",
            "type=file; a\rtype=file; b\n",
            "type=file; a\ntype=dir; a\n",
            "type=file; a",
            "type=file;size=x; a\r\n",
        ] {
            assert!(entries(root, "MLSD", bad.as_bytes()).is_err());
        }
    }
}
