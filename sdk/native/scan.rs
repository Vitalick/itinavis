//! Stable diagnostic codes for optional server scans. No server text, file
//! names or shell input crosses the ABI as an error message.
use std::io;

macro_rules! reasons {
    ($($name:ident = $code:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[repr(u32)]
        pub enum ScanFailure {
            $($name = $code),+
        }

        impl ScanFailure {
            /// Zero means success. Unknown codes from newer providers still
            /// invalidate the scan but cannot become an invalid discriminant.
            pub fn from_code(code: u32) -> Option<Self> {
                match code {
                    0 => None,
                    $($code => Some(Self::$name),)+
                    _ => Some(Self::Unreported),
                }
            }
        }
    };
}

reasons! {
    Unreported = 1,
    MissingPluginSupport = 2,
    Elevated = 3,
    InvalidPath = 4,
    Rejected = 5,
    Transport = 6,
    Timeout = 7,
    TooLarge = 8,
    Incomplete = 9,
    Permission = 10,
    MissingCommand = 11,
    UnsupportedOptions = 12,
    CommandFailed = 13,
    InvalidOutput = 14,
    RootMismatch = 15,
    RootChanged = 16,
    RootUnavailable = 17,
    UnsupportedQuery = 18,
    Encoding = 19,
    MissingFile = 20,
    EntryLimit = 21,
    PathLimit = 22,
    MissingFind = 23,
    MissingDu = 24,
    MissingGrep = 25,
    MissingHelper = 26,
}

impl std::fmt::Display for ScanFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ScanFailure {}

impl ScanFailure {
    pub fn from_error(error: &io::Error) -> Self {
        if let Some(reason) = error.get_ref().and_then(|e| e.downcast_ref::<Self>()) {
            return *reason;
        }
        match error.kind() {
            io::ErrorKind::TimedOut => Self::Timeout,
            io::ErrorKind::FileTooLarge => Self::TooLarge,
            io::ErrorKind::InvalidInput => Self::InvalidPath,
            io::ErrorKind::InvalidData => Self::InvalidOutput,
            io::ErrorKind::UnexpectedEof => Self::Incomplete,
            io::ErrorKind::PermissionDenied => Self::Permission,
            io::ErrorKind::NotFound => Self::MissingFile,
            io::ErrorKind::Unsupported => Self::MissingPluginSupport,
            _ => Self::Transport,
        }
    }
}
