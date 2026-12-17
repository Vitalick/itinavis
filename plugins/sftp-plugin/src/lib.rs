//! SFTP protocol, remote file operations and server-side copy.
include!("../register.rs");
itinavis_plugins::export_host_bridge!();
itinavis_fs_sdk::export_filesystem!(request);

// Unit tests run as the host. Native builds call the loader's callbacks.
#[cfg(test)]
use itinavis_plugins as host;
#[cfg(not(test))]
use itinavis_plugins::client as host;

mod files;
mod stream;

use files::Session as SftpSession;
use itinavis_files::Location;
use itinavis_fs_sdk::{Reply, store};
use itinavis_ssh_api::{
    channel::{Channels, Du, SCAN_DU, SCAN_TEXT, SCAN_TREE, ScanV2, SearchText, Stream, Tree},
    wire::ConnectError,
};
use std::{
    io,
    sync::{Arc, OnceLock},
    time::Duration,
};
use stream::Pipe;
use tokio::runtime::Runtime;

static CHANNELS: OnceLock<Channels> = OnceLock::new();
static SCAN: OnceLock<ScanV2> = OnceLock::new();

/// # Safety
/// The host pins the scan export from the same SSH provider as CHANNELS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_sftp_bind_scan_v2(scan: ScanV2) {
    let _ = SCAN.set(scan);
}

static TREE: OnceLock<Tree> = OnceLock::new();
static DU: OnceLock<Du> = OnceLock::new();
static SEARCH_TEXT: OnceLock<SearchText> = OnceLock::new();

/// # Safety
/// The host supplies the permanent table of the active SSH engine.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_sftp_bind_v1(api: Channels) {
    let _ = CHANNELS.set(api);
}

/// # Safety
/// The host pins the tree export from the same SSH provider as CHANNELS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_sftp_bind_tree_v1(tree: Tree) {
    let _ = TREE.set(tree);
}

/// # Safety
/// The host pins the summary export from the same SSH provider as CHANNELS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_sftp_bind_du_v1(du: Du) {
    let _ = DU.set(du);
}

/// # Safety
/// The host pins the search export from the same SSH provider as CHANNELS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_sftp_bind_search_text_v1(search: SearchText) {
    let _ = SEARCH_TEXT.set(search);
}

struct Connection {
    endpoint: (String, u16),
    runtime: Arc<Runtime>,
    stream: Pipe,
}
impl Connection {
    fn du(
        &self,
        path: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.stream.scan(SCAN_DU, None, path, check, emit)
    }
    fn tree(
        &self,
        path: &str,
        levels: Option<u32>,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.stream.scan(SCAN_TREE, levels, path, check, emit)
    }
    fn search(
        &self,
        request: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.stream.scan(SCAN_TEXT, None, request, check, emit)
    }
    fn same_scope(&self, other: &Self) -> bool {
        self.stream.same_scope(&other.stream)
    }
    fn copy_stream(&self) -> io::Result<Pipe> {
        self.stream.copy_stream()
    }
    fn wait<T>(
        &self,
        setup: impl Future<Output = Result<T, russh_sftp::client::error::Error>>,
    ) -> io::Result<T> {
        self.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(30), setup)
                .await
                .map_err(|_| io::ErrorKind::TimedOut)?
                .map_err(io::Error::from)
        })
    }
}
fn request(_: u64, bytes: &[u8]) -> io::Result<Reply> {
    let info: Stream = serde_json::from_slice(bytes).map_err(|_| io::ErrorKind::InvalidInput)?;
    let api = CHANNELS.get().ok_or(io::ErrorKind::NotConnected)?;
    let stream = Pipe::new(info.id, api);
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?,
    );
    let connection = Connection {
        endpoint: info.endpoint,
        runtime: runtime.clone(),
        stream: stream.clone(),
    };
    let opened = runtime.block_on(async {
        let session = tokio::time::timeout(
            Duration::from_secs(if info.elevated { 10 } else { 30 }),
            SftpSession::new(stream),
        )
        .await;
        let sftp = match session {
            Ok(Ok(s)) => s,
            _ if info.password => return Err(ConnectError::SudoDenied),
            _ if info.elevated => return Err(ConnectError::SudoUnavailable),
            Ok(Err(err)) => return Err(ConnectError::Sftp(err.to_string())),
            Err(_) => return Err(io::Error::from(io::ErrorKind::TimedOut).into()),
        };
        let path = tokio::time::timeout(Duration::from_secs(30), sftp.home())
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
            .map_err(|e| ConnectError::Sftp(e.to_string()))?;
        Ok((sftp, files::login_path(path)?))
    });
    Reply::json(opened.map(|(sftp, path)| {
        let source = Arc::new(files::Remote {
            connection,
            home: path.clone(),
            copier: Default::default(),
            elevated: info.elevated,
            sftp,
            runtime,
        });
        store(Location { source, path })
    }))
}
