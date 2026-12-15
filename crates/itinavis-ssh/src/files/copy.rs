//! OpenSSH copy-data v1 requires both handles to belong to the same SFTP
//! channel. Keep one lazy channel for these requests on the destination SSH
//! connection. No path is sent to a shell or interpreted as a command.
use super::{
    Error, FileAttributes, FileType, OpenFlags, Remote, StatusCode, abi, sftp_error, wire,
};
use crate::{Connection, accepted};
use itinavis_plugins::{Plugin, dispatch_bytes};
use russh_sftp::{client::RawSftpSession, protocol::Packet};
use std::{
    io,
    path::Path,
    sync::{Arc, OnceLock},
};

fn copy_chunk(version: &str) -> Option<u64> {
    let size = dispatch_bytes(Plugin::Sftp, abi::COPY_DATA, version.as_bytes()).ok()?;
    // Zero length means "copy through EOF". Keep the interval between
    // cancellation checks bounded even with a replacement provider.
    (1..=16 * 1024 * 1024).contains(&size).then_some(size)
}

struct CopyChannel {
    session: RawSftpSession,
    chunk: u64,
}

#[derive(Default)]
pub(crate) struct Copier {
    channel: OnceLock<Option<CopyChannel>>,
    #[cfg(test)]
    pub(crate) completed: std::sync::atomic::AtomicUsize,
}

impl Copier {
    #[cfg(test)]
    pub(crate) fn without_extension(&self) {
        assert!(self.channel.set(None).is_ok());
    }

    fn channel(&self, dest: &Connection) -> Option<&CopyChannel> {
        self.channel
            .get_or_init(|| {
                dest.wait(async {
                    let mut channel = dest.ssh.channel_open_session().await?;
                    channel.request_subsystem(true, "sftp").await?;
                    accepted(&mut channel, "SFTP").await?;
                    let session = RawSftpSession::new(channel.into_stream());
                    let version = session.init().await?;
                    Ok(version
                        .extensions
                        .get("copy-data")
                        .and_then(|v| copy_chunk(v))
                        .map(|chunk| CopyChannel { session, chunk }))
                })
                .ok()
                .flatten()
            })
            .as_ref()
    }
}

fn same_transport_scope(a: &Connection, b: &Connection) -> bool {
    a.endpoint == b.endpoint
        && a.login == b.login
        && a.verified_host.is_some()
        && a.verified_host == b.verified_host
        && match (&a.via, &b.via) {
            (None, None) => true,
            // A name like "localhost" is relative to the gateway. Require
            // the very same authenticated hop, not a matching display name.
            (Some(a), Some(b)) => Arc::ptr_eq(&a.ssh, &b.ssh),
            _ => false,
        }
}

fn same_file(a: &FileAttributes, b: &FileAttributes) -> bool {
    a.file_type() == FileType::File
        && b.file_type() == FileType::File
        && a.size == b.size
        && a.uid == b.uid
        && a.gid == b.gid
        && a.mtime == b.mtime
        && a.permissions == b.permissions
}

fn request(input: &str, output: &str, offset: u64, length: u64) -> Vec<u8> {
    // SSH strings are counted binary data. OpenSSH's opaque handles can
    // contain NULs. A length of zero means "through EOF", never a no-op.
    let mut data = Vec::with_capacity(input.len() + output.len() + 32);
    let handle = |data: &mut Vec<u8>, handle: &str| {
        data.extend_from_slice(&(handle.len() as u32).to_be_bytes());
        data.extend_from_slice(handle.as_bytes());
    };
    handle(&mut data, input);
    data.extend_from_slice(&offset.to_be_bytes());
    data.extend_from_slice(&length.to_be_bytes());
    handle(&mut data, output);
    data.extend_from_slice(&offset.to_be_bytes());
    data
}

impl Remote {
    pub(super) fn server_copy(
        &self,
        source: &Self,
        from: &Path,
        to: &Path,
        advance: &mut dyn FnMut(u64) -> io::Result<()>,
    ) -> io::Result<bool> {
        if self.elevated
            || source.elevated
            || self.home != source.home
            || !same_transport_scope(&self.connection, &source.connection)
        {
            return Ok(false);
        }
        let from = wire(from)?;
        let target = self.new_target(to)?;
        let original = source
            .runtime
            .block_on(source.sftp.symlink_metadata(&from))
            .map_err(sftp_error)?;
        if original.file_type() != FileType::File {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let Some(size) = original.size else {
            return Ok(false);
        };
        let Some(CopyChannel {
            session: raw,
            chunk,
        }) = self.copier.channel(&self.connection)
        else {
            return Ok(false);
        };
        let temp =
            wire(&to.with_file_name(format!(".itinavis-{:032x}.part", rand::random::<u128>())))?;
        advance(0)?;
        self.runtime.block_on(async {
            let Ok(visible) = raw.lstat(&from).await else {
                return Ok(false);
            };
            if !same_file(&visible.attrs, &original) {
                return Ok(false);
            }
            let input = match raw
                .open(&from, OpenFlags::READ, FileAttributes::default())
                .await
            {
                Ok(file) => file.handle,
                Err(Error::Status(s)) if s.status_code == StatusCode::PermissionDenied => {
                    return Ok(false);
                }
                Err(e) => return Err(sftp_error(e)),
            };
            let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
            let attrs = FileAttributes {
                permissions: Some(0o600),
                ..Default::default()
            };
            let output = match raw.open(&temp, flags, attrs).await {
                Ok(file) => file.handle,
                Err(e) => {
                    let _ = raw.close(input).await;
                    return Err(sftp_error(e));
                }
            };
            let result: io::Result<bool> = async {
                // A forced subsystem or a per-key chroot can change the
                // namespace even for one login. Require both existing tabs to
                // see our fresh random staging name before copying any bytes.
                let created = raw.fstat(&output).await.map_err(sftp_error)?.attrs;
                for view in [source, self] {
                    let Ok(meta) = view.sftp.symlink_metadata(&temp).await else {
                        return Ok(false);
                    };
                    if !same_file(&created, &meta) {
                        return Ok(false);
                    }
                }
                if !same_file(
                    &raw.fstat(&input).await.map_err(sftp_error)?.attrs,
                    &original,
                ) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut offset = 0;
                while offset < size {
                    let length = (size - offset).min(*chunk);
                    let command = request(&input, &output, offset, length);
                    match raw
                        .extended("copy-data", command)
                        .await
                        .map_err(sftp_error)?
                    {
                        Packet::Status(s) if s.status_code == StatusCode::Ok => {}
                        Packet::Status(s)
                            if offset == 0 && s.status_code == StatusCode::OpUnsupported =>
                        {
                            return Ok(false);
                        }
                        Packet::Status(s) => return Err(sftp_error(Error::Status(s))),
                        _ => return Err(io::ErrorKind::InvalidData.into()),
                    }
                    offset += length;
                    advance(length)?;
                }
                let final_data = raw.fstat(&output).await.map_err(sftp_error)?.attrs;
                if final_data.size != Some(size)
                    || !same_file(
                        &final_data,
                        &raw.lstat(&temp).await.map_err(sftp_error)?.attrs,
                    )
                    || !same_file(
                        &original,
                        &raw.fstat(&input).await.map_err(sftp_error)?.attrs,
                    )
                    || !same_file(
                        &original,
                        &raw.lstat(&from).await.map_err(sftp_error)?.attrs,
                    )
                    || !same_file(
                        &original,
                        &source
                            .sftp
                            .symlink_metadata(&from)
                            .await
                            .map_err(sftp_error)?,
                    )
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                advance(0)?;
                Ok(true)
            }
            .await;
            let written = raw.close(output).await;
            let read = raw.close(input).await;
            let publish: io::Result<bool> = async {
                let ready = result?;
                written.map_err(sftp_error)?;
                read.map_err(sftp_error)?;
                if ready {
                    raw.rename(&temp, &target).await.map_err(sftp_error)?;
                    #[cfg(test)]
                    self.copier
                        .completed
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                Ok(ready)
            }
            .await;
            if !matches!(publish, Ok(true)) {
                raw.remove(&temp).await.map_err(sftp_error)?;
            }
            publish
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_data_requires_a_known_version_and_nonzero_chunk() {
        assert_eq!(copy_chunk("1"), Some(2 * 1024 * 1024));
        for version in ["", "0", "1.0", "1\0", "2"] {
            assert_eq!(copy_chunk(version), None);
        }
    }

    #[test]
    fn copy_request_keeps_binary_handles_and_large_offsets() {
        let offset = u64::from(u32::MAX) + 1;
        assert_eq!(
            request("\0A", "B\0", offset, 17),
            [
                0, 0, 0, 2, 0, b'A', 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 17, 0, 0, 0, 2,
                b'B', 0, 0, 0, 0, 1, 0, 0, 0, 0
            ]
        );
    }
}
