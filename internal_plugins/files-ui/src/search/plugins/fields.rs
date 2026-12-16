use super::*;
use chrono::{DateTime, Local, Utc};
use std::time::{SystemTime, UNIX_EPOCH};

const LISTING: &[(&str, &str)] = &[
    ("full_name", "search_plugin_full_name"),
    ("name", "name"),
    ("extension", "search_plugin_extension"),
    ("path", "prop_path"),
    ("full_path", "search_plugin_full_path"),
    ("length", "search_plugin_length"),
    ("size", "search_plugin_size"),
    ("modified", "search_plugin_modified"),
    ("modified_time", "search_plugin_modified_time"),
    ("attributes", "field_attributes"),
    ("flags", "search_plugin_flags"),
    ("archive", "search_archive_bit"),
    ("readonly", "search_readonly"),
    ("hidden", "search_hidden"),
    ("system", "search_system"),
    ("folder", "field_folder"),
    ("compressed", "search_compressed"),
    ("encrypted", "search_encrypted"),
    ("sparse", "search_plugin_sparse"),
    ("offline", "search_plugin_offline"),
    ("link", "prop_link"),
    ("permissions", "prop_mode"),
    ("owner", "field_owner"),
    ("group", "field_group"),
];

const LOCAL: &[(&str, &str)] = &[
    ("paired_extension", "search_plugin_pair"),
    ("created", "search_plugin_created"),
    ("created_time", "search_plugin_created_time"),
    ("accessed", "search_plugin_accessed"),
    ("accessed_time", "search_plugin_accessed_time"),
];

pub(super) fn paired(file: &str, extension: &str) -> Option<bool> {
    let path = std::path::Path::new(file);
    if !path.is_absolute() {
        return None;
    }
    let other = path.with_extension(extension);
    if other == path || (cfg!(windows) && other.to_str()?.eq_ignore_ascii_case(file)) {
        return Some(false);
    }
    #[cfg(windows)]
    let _guards = crate::search::index::pin_property(path).ok()?;
    match std::fs::symlink_metadata(other) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return None;
                }
            }
            Some(meta.is_file())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

pub(crate) fn available(local: bool) -> impl Iterator<Item = (&'static str, &'static str)> {
    let names = LISTING.iter().chain(LOCAL.iter().filter(move |_| local));
    #[cfg(windows)]
    let names = names.chain(windows::NAMES.iter().filter(move |_| local));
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
        #[cfg(windows)]
        _ => windows::value(path, key)?,
        #[cfg(not(windows))]
        _ => return None,
    })
}

#[cfg(windows)]
mod windows;
