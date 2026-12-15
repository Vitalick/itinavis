//! Consume one READDIR response at a time on the original authenticated
//! channel. A cancelled request closes only its own directory handle.
use super::{Entry, Error, Path, StatusCode, child, io, listed_entry, sftp_error, wire};
use russh_sftp::client::RawSftpSession;
use std::time::Duration;

#[cfg(test)]
mod tests;

pub(super) async fn read(
    session: &RawSftpSession,
    folder: &Path,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<Vec<Entry>> {
    check()?;
    // Always consume OPENDIR so we know which handle to close, even if a
    // navigation change came in while waiting for the server.
    let handle = session
        .opendir(wire(folder)?)
        .await
        .map_err(sftp_error)?
        .handle;
    let result = collect(session, &handle, folder, check).await;
    let closed = session.close(handle).await;
    let mut entries = result?;
    closed.map_err(sftp_error)?;
    check()?;
    entries.sort_by_cached_key(|e| {
        (
            e.kind,
            e.path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase(),
        )
    });
    Ok(entries)
}

async fn collect(
    session: &RawSftpSession,
    handle: &str,
    folder: &Path,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    loop {
        check()?;
        // Poll cancellation while waiting for the same in-flight response.
        // Resubmitting READDIR here would skip a page.
        let mut pending = std::pin::pin!(session.readdir(handle));
        let reply = loop {
            match tokio::time::timeout(Duration::from_millis(80), &mut pending).await {
                Ok(reply) => break reply,
                Err(_) => check()?,
            }
        };
        let page = match reply {
            Ok(name) => name.files,
            Err(Error::Status(status)) if status.status_code == StatusCode::Eof => break,
            Err(error) => return Err(sftp_error(error)),
        };
        if page.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Append, never re-copy earlier pages as part of the next batch.
        entries.reserve(page.len());
        for item in page {
            if !matches!(item.filename.as_str(), "." | "..") {
                entries.push(listed_entry(child(folder, &item.filename)?, &item.attrs));
            }
        }
    }
    Ok(entries)
}
