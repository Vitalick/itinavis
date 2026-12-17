use super::*;
use chrono::{DateTime, Local, Utc};
use std::{
    cmp::{Ordering, Reverse},
    ffi::{OsStr, OsString},
};

fn extension(entry: &Entry) -> Option<&OsStr> {
    if entry.kind == Kind::File {
        entry.path.extension()
    } else {
        None
    }
}

fn attributes(bits: u32) -> String {
    let mut text = String::new();
    for (flag, code) in [
        (0x01, 'R'),
        (0x02, 'H'),
        (0x04, 'S'),
        (0x10, 'D'),
        (0x20, 'A'),
        (0x400, 'L'),
        (0x800, 'C'),
        (0x1000, 'O'),
        (0x4000, 'E'),
    ] {
        if bits & flag != 0 {
            text.push(code);
        }
    }
    if text.is_empty() {
        text.push('-');
    }
    text
}

fn modified(time: std::time::SystemTime) -> Option<String> {
    let seconds = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).ok()?,
        Err(e) => {
            -i64::try_from(e.duration().as_secs()).ok()?
                - i64::from(e.duration().subsec_nanos() != 0)
        }
    };
    let utc = DateTime::<Utc>::from_timestamp(seconds, 0)?;
    Some(
        utc.with_timezone(&Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
    )
}

pub(crate) fn value(entry: &Entry, id: &str, exact: bool) -> Option<String> {
    let meta = entry.metadata;
    match id {
        "name" => Some(entry.path.file_name()?.to_string_lossy().into_owned()),
        "extension" if entry.kind == Kind::Folder => Some(label("columns.folder")),
        "extension" => Some(extension(entry)?.to_string_lossy().into_owned()),
        "size" => entry.size.map(|bytes| format_size(bytes, exact)),
        "modified" => modified(meta.modified?),
        "attributes" => meta.attributes.map(attributes),
        "permissions" => meta
            .permissions
            .map(|bits| format!("{:04o}", bits & 0o7777)),
        "owner" => meta.uid.map(|uid| uid.to_string()),
        "group" => meta.gid.map(|gid| gid.to_string()),
        _ => None,
    }
}

fn compare<T: Ord>(a: Option<T>, b: Option<T>, descending: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if descending => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (a, b) => a.is_none().cmp(&b.is_none()),
    }
}

// Keep the full filename including all extensions. Case-sensitive servers
// can store two names that have the same lowercase spelling.
fn name_key(entry: &Entry) -> Option<(String, OsString)> {
    let name = entry.path.file_name()?;
    Some((name.to_string_lossy().to_lowercase(), name.to_owned()))
}

fn sort_text<K: Ord>(entries: &mut [Entry], descending: bool, key: impl Fn(&Entry) -> Option<K>) {
    if descending {
        entries.sort_by_cached_key(|e| Reverse(key(e)));
    } else {
        entries.sort_by_cached_key(|e| {
            let value = key(e);
            (value.is_none(), value)
        });
    }
}

// Stable passes preserve explicit secondary keys. Start with ascending names
// so ties do not inherit the previous column's order or a server's READDIR order.
pub(super) fn sort(entries: &mut [Entry], keys: &[SortKey]) {
    if !keys.iter().any(|key| key.id == "name") {
        sort_text(entries, false, name_key);
    }
    for key in keys.iter().rev() {
        let desc = key.descending;
        match key.id.as_str() {
            "name" => sort_text(entries, desc, name_key),
            "extension" => sort_text(entries, desc, |e| {
                Some(extension(e)?.to_string_lossy().to_lowercase())
            }),
            "size" => entries.sort_by(|a, b| compare(a.size, b.size, desc)),
            "modified" => {
                entries.sort_by(|a, b| compare(a.metadata.modified, b.metadata.modified, desc))
            }
            "attributes" => {
                entries.sort_by(|a, b| compare(a.metadata.attributes, b.metadata.attributes, desc))
            }
            "permissions" => entries
                .sort_by(|a, b| compare(a.metadata.permissions, b.metadata.permissions, desc)),
            "owner" => entries.sort_by(|a, b| compare(a.metadata.uid, b.metadata.uid, desc)),
            "group" => entries.sort_by(|a, b| compare(a.metadata.gid, b.metadata.gid, desc)),
            _ => {}
        }
    }
    entries.sort_by_key(|e| e.kind);
}
