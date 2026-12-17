//! Batch just the files selected by the host. A malformed or incomplete
//! response must never turn unchecked files into false negatives.
use super::{Path, PathBuf, Remote, io, wire};
use itinavis_ssh_api::channel::{SEARCH_FILES, SEARCH_LIMIT, TREE_PATH_LIMIT};
use std::{collections::HashMap, io::ErrorKind::InvalidData};

pub(super) fn run(
    remote: &Remote,
    root: &Path,
    paths: &[PathBuf],
    text: &str,
    case: bool,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<HashMap<PathBuf, bool>> {
    let mode = if case {
        "exact"
    } else if text.is_ascii() {
        "ascii"
    } else {
        "unicode"
    };
    // UTF-8 decoding may insert a replacement or strip a BOM. Two non-ASCII
    // letters can fold down to ASCII, so an ASCII-only miss is ambiguous too.
    if text.is_empty()
        || text.len() > TREE_PATH_LIMIT
        || text.contains(['\n', '\r', '\0', '\u{feff}', '\u{fffd}'])
        || !case && text.contains(['K', 'ſ'])
    {
        return Err(io::Error::other(
            itinavis_files::ScanFailure::UnsupportedQuery,
        ));
    }
    wire(root)?;
    let mut request = format!("{mode}\n{text}\n");
    let header = request.len();
    let mut found = HashMap::new();
    let mut files = HashMap::new();
    let mut pending = paths.iter().peekable();
    while pending.peek().is_some() {
        check()?;
        request.truncate(header);
        files.clear();
        while let Some(&path) = pending.peek() {
            if !path.starts_with(root) || path == root {
                return Err(InvalidData.into());
            }
            let name = wire(path)?;
            if name.contains(['\r', '\n']) || name.len() > TREE_PATH_LIMIT {
                pending.next();
                continue;
            }
            if files.len() == SEARCH_FILES || request.len() + name.len() + 1 > SEARCH_LIMIT {
                break;
            }
            pending.next();
            request.push_str(&name);
            request.push('\n');
            files.insert(name, path);
        }
        if files.is_empty() {
            break;
        }
        let mut output = Vec::new();
        remote.connection.search(&request, check, &mut |chunk| {
            if output.len() + chunk.len() > SEARCH_LIMIT * 4 {
                return Err(InvalidData.into());
            }
            output.extend_from_slice(chunk);
            Ok(())
        })?;
        let response = str::from_utf8(&output).map_err(|_| InvalidData)?;
        found.extend(decode(&files, response)?);
    }
    Ok(found)
}

fn decode(files: &HashMap<String, &PathBuf>, response: &str) -> io::Result<HashMap<PathBuf, bool>> {
    if !response.ends_with('\n') || response.contains('\r') {
        return Err(InvalidData.into());
    }
    let mut found: HashMap<_, _> = files.values().map(|&p| (p.clone(), false)).collect();
    let mut lines = response.lines();
    for boundary in ["matches", "verify", "fold", "done"] {
        loop {
            let line = lines.next().ok_or(InvalidData)?;
            if line == boundary {
                break;
            }
            let &path = files.get(line).ok_or(InvalidData)?;
            match boundary {
                // First section lists inaccessible files. After the hits,
                // any UTF-16 BOM overrides even an apparent positive.
                "verify" => *found.get_mut(path).ok_or(InvalidData)? = true,
                // A case-sensitive hit is unambiguous. For a miss with
                // non-ASCII case variants, defer to the UTF-8 decoder.
                "done" if found.get(path) != Some(&false) => {}
                _ => {
                    found.remove(path);
                }
            }
        }
    }
    if lines.next().is_some() {
        return Err(InvalidData.into());
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_complete_results_and_falls_back_per_uncertain_file() {
        let paths = ["/one", "/two", "/three", "/four", "/five"].map(PathBuf::from);
        let files = paths.iter().map(|p| (wire(p).unwrap(), p)).collect();
        let reply = "/five\nmatches\n/one\n/two\nverify\n/two\nfold\n/one\n/three\ndone\n";
        let result = decode(&files, reply).unwrap();
        assert_eq!(result.len(), 2);
        assert!(result[&paths[0]]);
        assert!(!result[&paths[3]]);
        assert!(decode(&files, reply.trim_end()).is_err());
        assert!(decode(&files, &reply.replace("/one", "/other")).is_err());
        assert!(decode(&files, &reply.replace("verify\n", "")).is_err());
        assert!(decode(&files, &format!("{reply}unexpected\n")).is_err());
    }
}
