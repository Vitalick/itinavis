use super::*;
use chrono::{DateTime, Local, Utc};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const LISTING: &[(&str, &str)] = &[
    ("full_name", "search.plugin.fields.full_name"),
    ("name", "columns.name"),
    ("extension", "search.plugin.fields.extension"),
    ("path", "properties.path"),
    ("full_path", "search.plugin.fields.full_path"),
    ("length", "search.plugin.fields.length"),
    ("size", "search.plugin.fields.size"),
    ("modified", "search.plugin.fields.modified"),
    ("modified_time", "search.plugin.fields.modified_time"),
    ("attributes", "columns.attributes"),
    ("flags", "search.plugin.fields.flags"),
    ("archive", "search.attributes.archive_bit"),
    ("readonly", "search.attributes.readonly"),
    ("hidden", "search.attributes.hidden"),
    ("system", "search.attributes.system"),
    ("folder", "columns.folder"),
    ("compressed", "search.attributes.compressed"),
    ("encrypted", "search.attributes.encrypted"),
    ("sparse", "search.plugin.fields.sparse"),
    ("offline", "search.plugin.fields.offline"),
    ("link", "properties.link"),
    ("permissions", "properties.mode"),
    ("owner", "columns.owner"),
    ("group", "columns.group"),
];

const LOCAL: &[(&str, &str)] = &[
    ("paired_extension", "search.plugin.fields.pair"),
    ("created", "search.plugin.fields.created"),
    ("created_time", "search.plugin.fields.created_time"),
    ("accessed", "search.plugin.fields.accessed"),
    ("accessed_time", "search.plugin.fields.accessed_time"),
];

struct NativeProperties;

trait SearchProperties {
    const NAMES: &'static [(&'static str, &'static str)];
    fn value(path: &Path, key: &str) -> Option<String>;
    fn paired(path: &Path, other: &Path) -> Option<bool>;
}

fn paired_file(path: &Path, accepted: impl FnOnce(&std::fs::Metadata) -> bool) -> Option<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => accepted(&meta).then(|| meta.is_file()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

pub(super) fn paired(file: &str, extension: &str) -> Option<bool> {
    let path = std::path::Path::new(file);
    if !path.is_absolute() {
        return None;
    }
    let other = path.with_extension(extension);
    if itinavis_files::same_local_path(&other, path) {
        return Some(false);
    }
    NativeProperties::paired(path, &other)
}

pub(crate) fn available(local: bool) -> impl Iterator<Item = (&'static str, &'static str)> {
    let names = LISTING.iter().chain(LOCAL.iter().filter(move |_| local));
    let names = names.chain(NativeProperties::NAMES.iter().filter(move |_| local));
    names.copied()
}

pub(crate) fn local_date(value: SystemTime) -> Option<DateTime<Local>> {
    let timestamp = match value.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).ok()?,
        Err(e) => {
            -i64::try_from(e.duration().as_secs()).ok()?
                - i64::from(e.duration().subsec_nanos() != 0)
        }
    };
    Some(DateTime::<Utc>::from_timestamp(timestamp, 0)?.with_timezone(&Local))
}

fn date(value: SystemTime, key: &str) -> Option<String> {
    let date = local_date(value)?;
    let fmt = if key.ends_with("_time") {
        "%H:%M:%S"
    } else {
        "%Y-%m-%d"
    };
    Some(date.format(fmt).to_string())
}

pub(crate) fn value(item: &Entry, key: &str) -> Option<String> {
    let path = &item.path;
    let m = item.metadata;
    let attr = |bit| m.attributes.map(|bits| bits & bit != 0);
    Some(match key {
        "full_name" => path.file_name()?.to_string_lossy().into_owned(),
        "name" => path.file_stem()?.to_string_lossy().into_owned(),
        "extension" => path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        "path" => path.parent()?.to_string_lossy().into_owned(),
        "full_path" => path.to_string_lossy().into_owned(),
        "length" => path.to_string_lossy().chars().count().to_string(),
        "paired_extension" if item.kind == Kind::File => path.to_str()?.to_owned(),
        "paired_extension" => return None,
        "size" => item.size?.to_string(),
        "modified" | "modified_time" => date(m.modified?, key)?,
        "created" | "created_time" | "accessed" | "accessed_time" => {
            let metadata = std::fs::symlink_metadata(path).ok()?;
            date(
                if key.starts_with("created") {
                    metadata.created()
                } else {
                    metadata.accessed()
                }
                .ok()?,
                key,
            )?
        }
        "attributes" => m.attributes?.to_string(),
        "flags" => columns::listing_value(item, "attributes", true)?,
        "permissions" | "owner" | "group" => columns::listing_value(item, key, true)?,
        "archive" => attr(0x20)?.to_string(),
        "readonly" => attr(1)
            .or_else(|| m.permissions.map(|mode| mode & 0o222 == 0))?
            .to_string(),
        "hidden" => item.hidden.to_string(),
        "system" => item.system.to_string(),
        "folder" => (item.kind == Kind::Folder).to_string(),
        "compressed" => attr(0x800)?.to_string(),
        "encrypted" => attr(0x4000)?.to_string(),
        "sparse" => attr(0x200)?.to_string(),
        "offline" => attr(0x1000)?.to_string(),
        "link" => m.symlink.or_else(|| attr(0x400))?.to_string(),
        _ => NativeProperties::value(path, key)?,
    })
}

#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;
