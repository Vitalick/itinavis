//! Native Itinavis module ABI. Every call passes two integers and returns
//! one integer. No Rust objects, pointers, heap allocations or ownership
//! cross the module boundary. Slot numbers are permanent within ABI v1.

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
    Viewer = 16 => "viewer", "lister",
    Editor = 17 => "editor", "interface",
    Sql = 18 => "sql", "interface",
    Import = 19 => "import", "interface",
    Transfers = 20 => "transfers", "interface",
    Pdf = 21 => "pdf", "lister",
    Image = 22 => "image", "lister",
    Markdown = 23 => "markdown", "lister",
    Json = 24 => "json", "lister",
    Yaml = 25 => "yaml", "lister",
    Toml = 26 => "toml", "lister",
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
                sdk::SCHEME => (false $(|| key == const {symbol($scheme)})*) as u64,
                sdk::CLI => (false $(|| key == const {symbol($cmd)})*) as u64,
                sdk::MENU => (false $(|| key == const {symbol(stringify!($action))})*) as u64,
                sdk::PROBE => (key == const { symbol(Plugin::$name.id()) }) as u64,
                $(0x100.. => $handler(operation, key),)?
                _ => 0,
            }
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
