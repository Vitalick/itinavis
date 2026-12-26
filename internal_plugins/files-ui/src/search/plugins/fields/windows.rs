//! Optional Windows properties. Only called for native files on the scan worker.
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::Read,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};
use windows::{
    Win32::{
        Storage::EnhancedStorage::{
            PKEY_Comment, PKEY_FileDescription, PKEY_FileVersion, PKEY_ItemTypeText,
            PKEY_Media_Year, PKEY_Music_AlbumTitle, PKEY_Music_Artist, PKEY_Music_Genre,
            PKEY_Music_TrackNumber, PKEY_Title,
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{IShellItem2, SHCreateItemFromParsingName},
    },
    core::PCWSTR,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_CASE_SENSITIVE_INFO,
    FILE_FLAG_OPEN_REPARSE_POINT, FileCaseSensitiveInfo, GetFileInformationByHandleEx,
    GetShortPathNameW,
};

fn sensitive(directory: &File) -> Option<String> {
    let mut info = FILE_CASE_SENSITIVE_INFO { Flags: 0 };
    // SAFETY: the live directory handle and output buffer match FileCaseSensitiveInfo.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            directory.as_raw_handle(),
            FileCaseSensitiveInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<FILE_CASE_SENSITIVE_INFO>() as u32,
        )
    };
    (ok != 0).then(|| (info.Flags & 1 != 0).to_string())
}

const ZONE_LIMIT: u64 = 8192;

fn zone_property(path: &Path, field: &str) -> Option<String> {
    // The base file and all its ancestors remain pinned by value(). Open only
    // this fixed, read-only stream. Do not follow or fetch any embedded links.
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(stream)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file()
        || metadata.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0
        || metadata.len() > ZONE_LIMIT
    {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(ZONE_LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > ZONE_LIMIT {
        return None;
    }
    let text = if let Some(data) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (pairs, rest) = data.as_chunks::<2>();
        if !rest.is_empty() {
            return None;
        }
        let wide: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        String::from_utf16(&wide).ok()?
    } else {
        String::from_utf8(bytes).ok()?
    };
    let mut in_zone = false;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            in_zone = line.eq_ignore_ascii_case("[ZoneTransfer]");
        } else if in_zone
            && let Some((name, value)) = line.split_once('=')
            && name.trim().eq_ignore_ascii_case(field)
        {
            return Some(value.trim().to_owned());
        }
    }
    None
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: constructed only after successful initialization on this worker.
        unsafe { CoUninitialize() };
    }
}

impl super::SearchProperties for super::NativeProperties {
    const NAMES: &'static [(&'static str, &'static str)] = &[
        ("short_name", "search.plugin.fields.short"),
        ("name_sensitive", "search.plugin.fields.case_name"),
        ("folder_sensitive", "search.plugin.fields.case_folder"),
        ("zone", "search.plugin.fields.zone"),
        ("download_url", "search.plugin.fields.download"),
        ("referrer_url", "search.plugin.fields.referrer"),
        ("comment", "search.plugin.fields.comment"),
        ("version", "search.plugin.fields.version"),
        ("file_type", "search.plugin.fields.type"),
        ("title", "search.plugin.fields.title"),
        ("artist", "search.plugin.fields.artist"),
        ("album", "search.plugin.fields.album"),
        ("year", "search.plugin.fields.year"),
        ("description", "search.plugin.fields.description"),
        ("track", "search.plugin.fields.track"),
        ("genre", "search.plugin.fields.genre"),
    ];

    fn paired(path: &Path, other: &Path) -> Option<bool> {
        let _guards = crate::search::index::pin_property(path).ok()?;
        super::paired_file(other, |meta| {
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
        })
    }

    fn value(path: &Path, key: &str) -> Option<String> {
        let (parents, file, entry) = crate::search::index::pin_property(path).ok()?;
        if entry.metadata.attributes? & FILE_ATTRIBUTE_OFFLINE != 0 {
            return None;
        }
        let regular = entry.kind == super::Kind::File;
        match key {
            "name_sensitive" => return sensitive(parents.last()?),
            "folder_sensitive" if !regular => return sensitive(&file),
            "zone" if regular => return zone_property(path, "ZoneId"),
            "download_url" if regular => return zone_property(path, "HostUrl"),
            "referrer_url" if regular => return zone_property(path, "ReferrerUrl"),
            _ => {}
        }
        let input: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        if key == "short_name" {
            let mut output = vec![0u16; 32768];
            // SAFETY: input is NUL terminated, output holds the specified number of wide chars.
            let len = unsafe {
                GetShortPathNameW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32)
            } as usize;
            if !(1..output.len()).contains(&len) {
                return None;
            }
            let name = OsString::from_wide(&output[..len]);
            return Some(Path::new(&name).file_name()?.to_string_lossy().into_owned());
        }
        let prop = match key {
            "comment" => PKEY_Comment,
            "version" => PKEY_FileVersion,
            "file_type" => PKEY_ItemTypeText,
            "title" => PKEY_Title,
            "artist" => PKEY_Music_Artist,
            "album" => PKEY_Music_AlbumTitle,
            "year" => PKEY_Media_Year,
            "description" => PKEY_FileDescription,
            "track" => PKEY_Music_TrackNumber,
            "genre" => PKEY_Music_Genre,
            _ => return None,
        };
        // SAFETY: The apartment, shell item and its returned buffer are local to
        // this call. Free the string before dropping the item, then uninitialize.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
            let _apartment = Apartment;
            let item: IShellItem2 =
                SHCreateItemFromParsingName(PCWSTR(input.as_ptr()), None).ok()?;
            if matches!(key, "year" | "track") {
                return item.GetUInt32(&prop).ok().map(|n| n.to_string());
            }
            let raw = item.GetString(&prop).ok()?;
            if raw.is_null() {
                return None;
            }
            let value = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0.cast()));
            value.filter(|v| !v.is_empty())
        }
    }
}
