use super::itinavis_import::{self as wire, Change, Charset, Display, Profile};
use std::{
    ffi::c_void,
    io::{self, Read},
    path::{Path, PathBuf},
};

pub(super) fn expand(input: &str) -> PathBuf {
    let input = input.trim().trim_matches('"');
    let mut expanded = String::new();
    let mut tail = input;
    while let Some((before, rest)) = tail.split_once('%') {
        let Some((name, after)) = rest.split_once('%') else {
            break;
        };
        expanded.push_str(before);
        if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '(' | ')'))
            && let Ok(value) = std::env::var(name)
        {
            expanded.push_str(&value);
        } else {
            expanded.push('%');
            expanded.push_str(name);
            expanded.push('%');
        }
        tail = after;
    }
    expanded.push_str(tail);
    PathBuf::from(expanded)
}

pub(super) fn read(path: &Path, charset: Charset, display: Display) -> io::Result<Profile> {
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(wire::MAX_BYTES + 1).read_to_end(&mut bytes)?;
    parse(&bytes, charset, display)
}

// Only known import fields can be applied and shown in the preview.
pub(super) fn setting_label(change: &Change) -> Option<&'static str> {
    Some(match change {
        Change::Color(id, _) => match id.as_str() {
            "base_text" => "settings.style.text",
            "base_bg" => "settings.style.background",
            "marked_row" => "settings.style.marked_row",
            "cursor_row" => "settings.style.cursor_row",
            "base_cursor_text" => "settings.style.cursor_text",
            _ => return None,
        },
        Change::Flag(id, _) => match id.as_str() {
            "top_bar" => "toolbar.top",
            "side_bar" => "toolbar.side",
            "pref_show_tabs" => "settings.tabs.show",
            "command" => "command.title",
            "buttons" => "toolbar.buttons",
            "solid_cursor" => "settings.style.solid_cursor",
            "solid_mark" => "settings.style.solid_mark",
            "parent_at_root" => "navigation.parent_at_root",
            "always_root" => "settings.drives.always_root",
            "show_hidden" => "settings.list.show_hidden",
            "show_system" => "settings.list.show_system",
            "dim_hidden" => "settings.list.dim_hidden",
            "hidden_badge" => "files.hidden_badge",
            "brackets" => "files.brackets",
            "suffix_dir" => "files.suffix_dir",
            "both_drive_bars" => "import.both_drive_bars",
            "pref_drive_bar" => "settings.drives.bar",
            "pref_drive_selector" => "settings.drives.selector",
            "show_path_bar" => "settings.list.show_path_bar",
            "crumb_bar" => "settings.list.crumb_bar",
            "show_columns" => "settings.list.show_columns",
            "show_status" => "settings.list.show_status",
            _ => return None,
        },
        _ => return None,
    })
}

// Validate the domain of every discriminator used to index the two sample
// panes and their editable fields. Unknown keys cannot mutate a setting.
fn supported(change: &Change) -> bool {
    match change {
        Change::View(i, _)
        | Change::ColumnView(i, _)
        | Change::Tree(i)
        | Change::Tabs(i, _)
        | Change::Sort(i, _) => *i < 2,
        Change::Color(..) | Change::Flag(..) => setting_label(change).is_some(),
        _ => true,
    }
}

unsafe extern "C" fn accept(ctx: *mut c_void, bytes: *const u8, len: usize) -> bool {
    if ctx.is_null() || bytes.is_null() || len == 0 || len > wire::MAX_REPLY {
        return false;
    }
    // SAFETY: the plugin borrows our output slot only for this call and
    // provides a readable buffer for the duration of the callback.
    let (slot, bytes) = unsafe {
        (
            &mut *ctx.cast::<Option<Profile>>(),
            std::slice::from_raw_parts(bytes, len),
        )
    };
    let Ok(result) = serde_json::from_slice::<Profile>(bytes) else {
        return false;
    };
    if slot.is_some() || !result.settings.iter().all(|row| supported(&row.change)) {
        return false;
    }
    *slot = Some(result);
    true
}

pub(super) fn parse(bytes: &[u8], charset: Charset, display: Display) -> io::Result<Profile> {
    if bytes.is_empty() || bytes.len() > wire::MAX_BYTES as usize {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // SAFETY: the versioned export has the SDK Decode signature.
    let decode = unsafe {
        itinavis_plugins::native_symbol::<wire::Decode>(
            itinavis_plugins::Plugin::Import,
            wire::SYMBOL,
        )
    };
    #[cfg(test)]
    let decode = decode.or(Some(itinavis_import_plugin::itinavis_ini_v1));
    let decode = decode.ok_or(io::ErrorKind::Unsupported)?;
    let mut result = None::<Profile>;
    // SAFETY: both buffers remain live across this synchronous call.
    let ok = unsafe {
        decode(
            bytes.as_ptr(),
            bytes.len(),
            charset as u8,
            display.resolution.0,
            display.resolution.1,
            display.dpi,
            std::ptr::from_mut(&mut result).cast(),
            accept,
        )
    };
    result
        .filter(|_| ok)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_paths_expand_before_opening() {
        let key = if cfg!(windows) { "APPDATA" } else { "HOME" };
        let root = std::env::var_os(key).unwrap();
        assert_eq!(
            expand(&format!("\"%{key}%/GHISLER/wincmd.ini\"")),
            PathBuf::from(root).join("GHISLER/wincmd.ini")
        );
        assert_eq!(expand("100%/x.ini"), PathBuf::from("100%/x.ini"));
    }
}
