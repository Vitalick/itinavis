//! Native Itinavis module ABI. Registration and metadata use integer queries.
//! Settings and byte operations borrow buffers for one synchronous call. Slot
//! numbers are permanent within ABI v1. Neither side frees the other's memory.

pub const ABI: u64 = 0x4954_4e53_0000_0001;
pub const VERSION: u32 = 0;
pub const SLOT: u32 = 1;
pub const REVISION: u32 = 2;
pub const REQUIRES: u32 = 3;
pub const SCHEME: u32 = 4;
pub const CLI: u32 = 5;
pub const MENU: u32 = 6;
pub const PROBE: u32 = 7;
pub const OPTIONAL: u32 = 8;
pub const METADATA_LEN: u32 = 9;
pub const METADATA_CHUNK: u32 = 10;
pub const SIDEBAR_LEN: u32 = 11;
pub const SIDEBAR_CHUNK: u32 = 12;
/// The handler receives symbol(action) and returns 1 for success.
pub const SIDEBAR_ACTION: u32 = 0x5349_4445;

#[doc(hidden)]
pub fn registration_chunk(bytes: &[u8], offset: u64) -> u64 {
    let mut word = [0; 8];
    if let Ok(offset) = usize::try_from(offset)
        && let Some(data) = bytes.get(offset..)
    {
        let len = data.len().min(8);
        word[..len].copy_from_slice(&data[..len]);
    }
    u64::from_le_bytes(word)
}

/// Returns the UTF-8 byte count or usize::MAX for unknown or invalid fields.
pub type SettingsQuery = unsafe extern "C" fn(u64, *const u8, usize, *mut u8, usize) -> usize;
static SETTINGS: std::sync::OnceLock<(Plugin, SettingsQuery)> = std::sync::OnceLock::new();

/// # Safety
/// The callback must stay valid for the lifetime of the loaded library.
#[doc(hidden)]
pub unsafe fn bind_settings(id: Plugin, query: SettingsQuery) {
    let _ = SETTINGS.set((id, query));
}

/// Read a validated value from this plugin's settings. Booleans are returned
/// as "true" or "false". Read on each new operation to pick up saved changes.
pub fn setting(key: &str) -> Option<String> {
    let (id, query) = SETTINGS.get()?;
    let mut buf = [0; 1024];
    // SAFETY: the installed callback is permanent, both buffers live through
    // this call and only the output array is writable.
    let len = unsafe {
        query(
            id.bit(),
            key.as_ptr(),
            key.len(),
            buf.as_mut_ptr(),
            buf.len(),
        )
    };
    std::str::from_utf8(buf.get(..len)?).ok().map(str::to_owned)
}

pub fn setting_bool(key: &str) -> Option<bool> {
    setting(key)?.parse().ok()
}

macro_rules! slots {
    ($($name:ident = $slot:literal => $id:literal, $kind:literal),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Plugin { $($name = $slot),+ }
        impl Plugin {
            pub const ALL: &'static [Self] = &[$(Self::$name),+];
            pub const fn id(self) -> &'static str {
                match self { $(Self::$name => $id),+ }
            }
            pub const fn kind(self) -> &'static str {
                match self { $(Self::$name => $kind),+ }
            }
            pub const fn bit(self) -> u64 { 1 << (self as u8) }
        }
    };
}

slots! {
    Files = 0 => "files", "filesystem",
    Terminal = 1 => "terminal", "terminal",
    LocalTerminal = 2 => "local-terminal", "terminal",
    Ssh = 3 => "ssh", "terminal",
    Sftp = 5 => "sftp", "filesystem",
    Ftp = 6 => "ftp", "filesystem",
    S3 = 7 => "s3", "filesystem",
    WebDav = 8 => "webdav", "filesystem",
    Http = 9 => "http", "filesystem",
    Rclone = 10 => "rclone", "filesystem",
    Serial = 11 => "serial", "terminal",
    Telnet = 12 => "telnet", "terminal",
    Raw = 13 => "raw", "terminal",
    Search = 14 => "search", "interface",
    Analysis = 15 => "analysis", "multi",
    Viewer = 16 => "viewer", "viewer",
    Editor = 17 => "editor", "interface",
    Sql = 18 => "sql", "interface",
    Import = 19 => "import", "interface",
    Transfers = 20 => "transfers", "interface",
    Pdf = 21 => "pdf", "viewer",
    Image = 22 => "image", "viewer",
    Markdown = 23 => "markdown", "viewer",
    Json = 24 => "json", "viewer",
    Yaml = 25 => "yaml", "viewer",
    Toml = 26 => "toml", "viewer",
    Table = 27 => "table", "viewer",
    Compat = 28 => "compat", "multi",
    Svg = 29 => "svg", "viewer",
    Web = 30 => "web", "viewer",
    Network = 31 => "network", "service",
}

// Intern the small, fixed vocabulary of host actions. The host still checks
// input syntax, permissions and user consent independently of this lookup.
pub const fn symbol(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut i = 0;
    let mut key = 0xcbf29ce484222325u64;
    while i < bytes.len() {
        key = (key ^ bytes[i] as u64).wrapping_mul(0x100000001b3);
        i += 1;
    }
    key
}

#[macro_export]
macro_rules! register {
    ($name:ident, $revision:literal,
     $(metadata: $metadata:expr,)?
     $(sidebar: $sidebar:expr,)?
     requires: [$($dependency:ident),* $(,)?],
     optional: [$($optional:ident),* $(,)?],
     schemes: [$($scheme:literal),* $(,)?],
     commands: [$($cmd:literal),* $(,)?],
     menu: [$($action:ident),* $(,)?] $(, handler: $handler:ident)? $(, bytes: $bytes:ident)? $(,)?) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn itinavis_plugin_v1(operation: u32, key: u64) -> u64 {
            use sdk::{Plugin, symbol};
            match operation {
                sdk::VERSION => sdk::ABI,
                sdk::SLOT => Plugin::$name.bit(),
                sdk::REVISION => $revision,
                sdk::REQUIRES => 0 $(| Plugin::$dependency.bit())*,
                sdk::OPTIONAL => 0 $(| Plugin::$optional.bit())*,
                $(
                    sdk::METADATA_LEN => $metadata.len() as u64,
                    sdk::METADATA_CHUNK => sdk::registration_chunk($metadata, key),
                )?
                $(
                    sdk::SIDEBAR_LEN => $sidebar.len() as u64,
                    sdk::SIDEBAR_CHUNK => sdk::registration_chunk($sidebar, key),
                )?
                sdk::SCHEME => (false $(|| key == const {symbol($scheme)})*) as u64,
                sdk::CLI => (false $(|| key == const {symbol($cmd)})*) as u64,
                sdk::MENU => (false $(|| key == const {symbol(stringify!($action))})*) as u64,
                sdk::PROBE => (key == const { symbol(Plugin::$name.id()) }) as u64,
                $(0x100.. => $handler(operation, key),)?
                _ => 0,
            }
        }
        /// # Safety
        /// The loader provides a permanent SDK v1 settings callback.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn itinavis_bind_settings_v1(query: sdk::SettingsQuery) {
            // SAFETY: the callback lives in the process executable.
            unsafe { sdk::bind_settings(sdk::Plugin::$name, query) }
        }
        $(
            /// # Safety
            /// The host provides an immutable byte slice valid until return.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn itinavis_plugin_bytes_v1(op:u32, data:*const u8, len:usize) -> u64 {
                if op < 0x100 || data.is_null() || len > isize::MAX as usize { return 0; }
                // SAFETY: the host guarantees validity for the synchronous call.
                $bytes(op, unsafe { std::slice::from_raw_parts(data, len) })
            }
        )?
    };
}
