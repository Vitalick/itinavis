//! Read-only FTP and FTPS mounts. Unverified RNTO cannot provide a conditional commit.
// Unit tests run as the host. Native builds call the loader's callbacks.
#[cfg(test)]
use itinavis_plugins as host;
#[cfg(not(test))]
use itinavis_plugins::client as host;

mod listing;
mod protocol;
use itinavis_files::{Entry, FileSource, Kind, Location, Publication, child_path};
use percent_encoding::percent_decode_str;
use protocol::{Mode, Settings, Transfer};
use std::{
    io::{self, ErrorKind, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use url::Url;

fn invalid() -> io::Error {
    ErrorKind::InvalidInput.into()
}
fn malformed() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "Invalid or incomplete FTP response")
}

struct Mount {
    settings: Arc<Settings>,
    prefix: PathBuf,
    url: Url,
    endpoint: String,
}

fn parse(raw: &str) -> io::Result<(Url, PathBuf, Mode)> {
    if raw.chars().any(char::is_control) || raw.contains(['?', '#', '\\']) || raw.trim() != raw {
        return Err(invalid());
    }
    let (scheme, rest) = raw.split_once("://").ok_or_else(invalid)?;
    let mode = match scheme {
        "ftp" => Mode::Plain,
        "ftps" => Mode::Explicit,
        "ftpsi" => Mode::Implicit,
        _ => return Err(invalid()),
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() || authority.contains(['@', '%']) {
        return Err(invalid());
    }
    let mut url = Url::parse(raw).map_err(|_| invalid())?;
    if url.host_str().is_none() || url.port() == Some(0) {
        return Err(invalid());
    }
    let mut prefix = PathBuf::from("/");
    if !path.is_empty() {
        for raw in path.strip_suffix('/').unwrap_or(path).split('/') {
            if raw.match_indices('%').any(|(i, _)| {
                raw.as_bytes()
                    .get(i + 1..i + 3)
                    .is_none_or(|hex| !hex.iter().all(u8::is_ascii_hexdigit))
            }) {
                return Err(invalid());
            }
            let name = percent_decode_str(raw)
                .decode_utf8()
                .map_err(|_| invalid())?;
            if name.contains(['/', '\\']) || name.chars().any(char::is_control) {
                return Err(invalid());
            }
            prefix = child_path(&prefix, name.as_ref().as_ref())?;
        }
    }
    if !url.path().ends_with('/') {
        url.path_segments_mut().map_err(|_| invalid())?.push("");
    }
    Ok((url, prefix, mode))
}

pub fn connect_with_account(
    url: &str,
    user: &str,
    password: &str,
    account: &str,
    read_only: bool,
) -> io::Result<Location> {
    if !read_only {
        return Err(io::Error::new(
            ErrorKind::Unsupported,
            "FTP does not support conditional publishing",
        ));
    }
    Ok(Location {
        source: Arc::new(mount(url, user, password, account)?),
        path: "/".into(),
    })
}

/// Read a file URL from a byte offset. A nonzero offset requires SIZE and REST.
/// Drain the stream to verify the length and final status. Callers must verify
/// their existing prefix independently as FTP provides no snapshot guarantee.
pub fn open_at(
    file_url: &str,
    user: &str,
    password: &str,
    account: &str,
    offset: u64,
) -> io::Result<Box<dyn Read + Send>> {
    if file_url.ends_with('/') {
        return Err(invalid());
    }
    let mut source = mount(file_url, user, password, account)?;
    let file = Path::new("/").join(source.prefix.file_name().ok_or_else(invalid)?);
    source.prefix.pop();
    source.retrieve(&file, offset)
}

fn mount(url: &str, user: &str, password: &str, account: &str) -> io::Result<Mount> {
    host::require(host::Plugin::Ftp)?;
    let (url, prefix, mode) = parse(url)?;
    let host = url
        .host_str()
        .ok_or_else(invalid)?
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    let port = url.port().unwrap_or(if matches!(mode, Mode::Implicit) {
        990
    } else {
        21
    });
    let settings = Settings::new(host.clone(), port, mode, user, password, account)?;
    Ok(Mount {
        settings,
        prefix,
        url,
        endpoint: format!("ftp:{host}"),
    })
}

impl Mount {
    fn wire(&self, path: &Path) -> io::Result<String> {
        let mut full = self.prefix.clone();
        let mut parts = path.components();
        if parts.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        for part in parts {
            let Component::Normal(name) = part else {
                return Err(invalid());
            };
            let name = name.to_str().ok_or_else(invalid)?;
            if name.contains('\\') || name.chars().any(char::is_control) {
                return Err(invalid());
            }
            full = child_path(&full, name.as_ref())?;
        }
        Ok(full.to_str().ok_or_else(invalid)?.replace('\\', "/"))
    }

    fn enumerate(&self, folder: &Path, strict: bool) -> io::Result<Vec<Entry>> {
        let path = self.wire(folder)?;
        let mut control = self.settings.login()?;
        for method in ["MLSD", "LIST", "NLST"] {
            match control.data(method, &path, 0) {
                Ok(stream) => {
                    let mut input = Vec::new();
                    const LIMIT: u64 = 4 * 1024 * 1024;
                    Transfer::new(control, stream, None)
                        .take(LIMIT + 1)
                        .read_to_end(&mut input)?;
                    if input.len() as u64 > LIMIT {
                        return Err(malformed());
                    }
                    return listing::entries(folder, &path, method, &input);
                }
                Err(error) if error.kind() == ErrorKind::Unsupported && method != "NLST" => {
                    // LIST/NLST may omit hidden files. They cannot prove absence.
                    if strict {
                        return Err(io::Error::new(
                            ErrorKind::Unsupported,
                            "FTP recursive operations require MLSD",
                        ));
                    }
                    continue;
                }
                Err(error) => return Err(error),
            }
        }
        Err(ErrorKind::Unsupported.into())
    }
    fn retrieve(&self, file: &Path, offset: u64) -> io::Result<Box<dyn Read + Send>> {
        let path = self.wire(file)?;
        if file.parent().is_none() {
            return Err(invalid());
        }
        let mut control = self.settings.login()?;
        let remaining = if offset == 0 {
            None
        } else {
            Some(
                control
                    .size(&path)?
                    .checked_sub(offset)
                    .ok_or_else(invalid)?,
            )
        };
        let data = control.data("RETR", &path, offset)?;
        Ok(Box::new(Transfer::new(control, data, remaining)))
    }
}

impl FileSource for Mount {
    fn publication(&self) -> Publication {
        Publication::ReadOnly
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        Some((&self.endpoint, self.settings.port))
    }
    fn storage_path(&self, path: &Path) -> PathBuf {
        self.prefix.join(path.strip_prefix("/").unwrap_or(path))
    }
    fn display_path(&self, path: &Path) -> String {
        let mut result = self.url.clone();
        if let Ok(mut builder) = result.path_segments_mut() {
            builder.pop_if_empty();
            for component in path.iter().skip(1) {
                builder.push(&component.to_string_lossy());
            }
        }
        result.into()
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.enumerate(folder, false)
    }
    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.enumerate(folder, true)
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        let Some(parent) = path.parent() else {
            return Ok(Some(Entry::posix(path.into(), Kind::Folder, None)));
        };
        Ok(self.list(parent)?.into_iter().find(|e| e.path == path))
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        Ok(self
            .transfer_info(path)?
            .is_some_and(|e| e.kind == Kind::Other))
    }
    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.retrieve(file, 0)
    }
}

#[path = "../register.rs"]
mod policy;
pub use policy::sdk;
#[path = "../../../sdk/native/ftp_wire.rs"]
mod wire_abi;
use itinavis_fs_sdk::Reply;
use wire_abi::Command;

itinavis_plugins::export_host_bridge!();
itinavis_fs_sdk::export_filesystem!(request);

fn request(_: u64, input: &[u8]) -> io::Result<Reply> {
    let command: Command = serde_json::from_slice(input).map_err(|_| ErrorKind::InvalidInput)?;
    match command {
        Command::Connect {
            url,
            user,
            password,
            account,
            read_only,
        } => Reply::object(connect_with_account(
            &url, &user, &password, &account, read_only,
        )?),
        Command::Open {
            url,
            user,
            password,
            account,
            offset,
        } => Reply::reader(open_at(&url, &user, &password, &account, offset)?),
    }
}
