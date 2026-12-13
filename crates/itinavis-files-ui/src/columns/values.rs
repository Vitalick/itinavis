use super::*;
use chrono::{DateTime, Local, Utc};
use std::cmp::Ordering;

fn extension(entry: &Entry) -> Option<String> {
    (entry.kind == Kind::File)
        .then(|| {
            entry
                .path
                .extension()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .flatten()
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

pub(super) fn value(entry: &Entry, id: &str, exact: bool) -> Option<String> {
    let meta = entry.metadata;
    match id {
        "name" => Some(entry.path.file_name()?.to_string_lossy().into_owned()),
        "extension" if entry.kind == Kind::Folder => Some(label("field_folder")),
        "extension" => extension(entry),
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

// Stable passes preserve secondary keys. Unknown data sorts last in either direction.
pub(super) fn sort(entries: &mut [Entry], keys: &[SortKey]) {
    for key in keys.iter().rev() {
        let desc = key.descending;
        match key.id.as_str() {
            "name" | "extension" => {
                let text = |e: &Entry| value(e, &key.id, false).map(|s| s.to_lowercase());
                if desc {
                    entries.sort_by_cached_key(|e| std::cmp::Reverse(text(e)));
                } else {
                    entries.sort_by_cached_key(|e| {
                        let value = text(e);
                        (value.is_none(), value)
                    });
                }
            }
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
