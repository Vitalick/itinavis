//! Windows renders Shell popups outside GPUI. Scope its process-wide
//! preference to the tracking loop, including any extension submenus.
use std::sync::OnceLock;
use windows::{
    Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    core::{PCSTR, w},
};

type ProcAddress = unsafe extern "system" fn() -> isize;
type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
type FlushMenuThemes = unsafe extern "system" fn();

struct ThemeApi {
    set: SetPreferredAppMode,
    flush: FlushMenuThemes,
}

impl ThemeApi {
    fn load() -> Option<Self> {
        // Earlier versions export a different function at ordinal 135.
        if windows_version::OsVersion::current().build < 18362 {
            return None;
        }
        // SAFETY: resolve the optional Windows 10 1903+ UxTheme entry points
        // from System32 only. Keep the module loaded for the cached functions.
        unsafe {
            let dll = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let set = GetProcAddress(dll, PCSTR(135usize as _))?;
            let flush = GetProcAddress(dll, PCSTR(136usize as _))?;
            Some(Self {
                set: std::mem::transmute::<ProcAddress, SetPreferredAppMode>(set),
                flush: std::mem::transmute::<ProcAddress, FlushMenuThemes>(flush),
            })
        }
    }

    fn switch(&self, mode: i32) -> i32 {
        // SAFETY: both functions are kept alive by the cached module. Flush
        // the cached menu colors before Windows paints the next popup.
        unsafe {
            let previous = (self.set)(mode);
            (self.flush)();
            previous
        }
    }
}

pub(super) struct MenuTheme {
    api: &'static ThemeApi,
    previous: i32,
}

impl MenuTheme {
    pub(super) fn apply(dark: bool) -> Option<Self> {
        const FORCE_DARK: i32 = 2;
        const FORCE_LIGHT: i32 = 3;
        static API: OnceLock<Option<ThemeApi>> = OnceLock::new();
        let api = API.get_or_init(ThemeApi::load).as_ref()?;
        let previous = api.switch(if dark { FORCE_DARK } else { FORCE_LIGHT });
        Some(Self { api, previous })
    }
}

impl Drop for MenuTheme {
    fn drop(&mut self) {
        self.api.switch(self.previous);
    }
}
