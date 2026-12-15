//! Read Explorer's pinned filesystem folders. Frequent and recent items are
//! deliberately excluded, including on systems that don't expose pin state.
use std::{collections::HashSet, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_Home_IsPinned,
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER},
        },
        UI::Shell::{
            BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName,
            SIGDN_FILESYSPATH,
        },
    },
    core::{Interface, PCWSTR, w},
};

/// Run on the catalog worker. The UI never waits for a shell folder to respond.
pub(super) fn load() -> Vec<PathBuf> {
    // SAFETY: All shell objects are created, used and dropped in this apartment.
    // Do not uninitialize a thread on which initialization failed.
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        return Vec::new();
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: One matching successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
    let _apartment = Apartment;
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    for folder in [
        w!("::{679F85CB-0220-4080-B29B-5540CC05AAB6}"), // Quick Access
        w!("::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}"), // Home
    ] {
        let Some(items) = children(folder) else {
            continue;
        };
        for _ in 0..512 {
            let mut item = [None];
            // SAFETY: The buffer has space for the one requested interface.
            if unsafe { items.Next(&mut item, None) }.is_err() {
                break;
            }
            let [Some(item)] = item else { break };
            if let Some(path) = pinned_folder(&item)
                && path.is_absolute()
                && seen.insert(path.to_string_lossy().to_lowercase())
            {
                paths.push(path);
            }
        }
    }
    paths
}

fn children(folder: PCWSTR) -> Option<IEnumShellItems> {
    // SAFETY: folder is one of the static, nul-terminated shell names above.
    unsafe {
        let home: IShellItem = SHCreateItemFromParsingName(folder, None).ok()?;
        home.BindToHandler(None, &BHID_EnumItems).ok()
    }
}

fn pinned_folder(item: &IShellItem) -> Option<PathBuf> {
    let item: IShellItem2 = item.cast().ok()?;
    let mask = SFGAO_FOLDER | SFGAO_FILESYSTEM;
    // SAFETY: Query only this shell item's attributes and pin flag. The path
    // returned by GetDisplayName is copied before freeing COM-owned storage.
    unsafe {
        if !item.GetBool(&PKEY_Home_IsPinned).ok()?.as_bool()
            || item.GetAttributes(mask).ok()? != mask
        {
            return None;
        }
        let display = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = OsString::from_wide(display.as_wide());
        CoTaskMemFree(Some(display.0.cast()));
        Some(path.into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn explorer_only_returns_distinct_absolute_paths_when_available() {
        let paths = super::load();
        let mut seen = std::collections::HashSet::new();
        for path in paths {
            assert!(path.is_absolute());
            assert!(seen.insert(path.to_string_lossy().to_lowercase()));
        }
    }
}
