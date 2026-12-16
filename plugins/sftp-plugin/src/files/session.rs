//! One negotiated channel for metadata, cancellable listings and file I/O.
//! Keep synchronous FileSource reads outside the executor (a copy can read
//! from another handle on this very same runtime).
use super::{Error, FileAttributes, OpenFlags, Read, Runtime, StatusCode, io, sftp_error};
use futures_util::stream::{self, BoxStream, FuturesOrdered, StreamExt};
use russh_sftp::{
    client::{Config, RawSftpSession, rawsession::Limits},
    extensions,
};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};

pub(crate) struct Session {
    pub(crate) raw: Arc<RawSftpSession>,
    config: Config,
    limits: Limits,
    fsync: bool,
}

impl Session {
    pub(crate) async fn new(
        stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    ) -> Result<Self, Error> {
        let config = Config::default();
        let mut raw = RawSftpSession::new_with_config(stream, config.clone());
        let version = raw.init().await?;
        let supports = |key| version.extensions.get(key).is_some_and(|v| v == "1");
        let mut limits = Limits::default();
        if supports(extensions::LIMITS) {
            limits = raw.limits().await?.into();
            raw.set_limits(limits);
        }
        Ok(Self {
            raw: Arc::new(raw),
            config,
            limits,
            fsync: supports(extensions::FSYNC),
        })
    }

    pub(crate) async fn home(&self) -> Result<String, Error> {
        self.raw
            .realpath(".")
            .await?
            .files
            .into_iter()
            .next()
            .map(|file| file.filename)
            .ok_or_else(|| Error::UnexpectedBehavior("Missing login directory".into()))
    }

    pub(super) async fn symlink_metadata(
        &self,
        path: impl Into<String>,
    ) -> Result<FileAttributes, Error> {
        Ok(self.raw.lstat(path).await?.attrs)
    }

    // Account for framing, type, id, string lengths and the write offset.
    fn payload(&self, handle: Option<&str>) -> io::Result<u32> {
        let (cap, max, overhead) = match handle {
            None => (self.config.max_packet_len, self.limits.read_len, 13),
            Some(h) => (
                self.config
                    .max_write_packet_len
                    .min(self.config.max_packet_len),
                self.limits.write_len,
                25 + h.len() as u64,
            ),
        };
        let size = u64::from(cap)
            .min(self.limits.packet_len.unwrap_or(u64::MAX))
            .saturating_sub(overhead)
            .min(max.unwrap_or(u64::MAX));
        if size == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(size as u32)
    }

    pub(super) fn reader(
        &self,
        runtime: Arc<Runtime>,
        path: String,
    ) -> io::Result<Box<dyn Read + Send>> {
        let size = self.payload(None)?;
        let handle = runtime
            .block_on(
                self.raw
                    .open(path, OpenFlags::READ, FileAttributes::empty()),
            )
            .map_err(sftp_error)?
            .handle;
        let raw = self.raw.clone();
        let file: Arc<str> = handle.as_str().into();
        // A small preview should not queue a full window of speculative reads.
        let first = read_chunk(raw.clone(), file.clone(), 0, size);
        let rest = stream::iter((u64::from(size)..).step_by(size as usize))
            .map(move |offset| read_chunk(raw.clone(), file.clone(), offset, size))
            .buffered(self.config.max_concurrent_reads.max(1));
        let chunks = stream::once(first).chain(rest).boxed();
        Ok(Box::new(Reader {
            chunks,
            handle: Some(handle),
            raw: self.raw.clone(),
            runtime,
            size,
            current: io::Cursor::default(),
        }))
    }

    pub(super) fn upload(
        &self,
        runtime: &Runtime,
        temp: &str,
        input: &mut dyn Read,
    ) -> io::Result<()> {
        let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
        let attrs = FileAttributes {
            permissions: Some(0o600),
            ..Default::default()
        };
        let handle = runtime
            .block_on(self.raw.open(temp, flags, attrs))
            .map_err(sftp_error)?
            .handle;
        let result = self.send(runtime, &handle, input);
        let close = runtime.block_on(self.raw.close(handle)).map_err(sftp_error);
        if let Err(error) = result.and(close) {
            // We own the temporary name only after the exclusive OPEN succeeds.
            let _ = runtime.block_on(self.raw.remove(temp));
            return Err(error);
        }
        Ok(())
    }

    fn send(&self, runtime: &Runtime, handle: &str, input: &mut dyn Read) -> io::Result<()> {
        let size = self.payload(Some(handle))? as usize;
        let mut pending = FuturesOrdered::new();
        let mut offset = 0;
        let result = loop {
            let mut chunk = vec![0; size];
            let n = match input.read(&mut chunk) {
                Ok(0) => break Ok(()),
                Ok(n) => n,
                Err(e) => break Err(e),
            };
            chunk.truncate(n);
            pending.push_back(self.raw.write(handle, offset, chunk));
            offset += n as u64;
            if pending.len() >= self.config.max_concurrent_writes.max(1)
                && let Some(Err(error)) = runtime.block_on(pending.next())
            {
                break Err(sftp_error(error));
            }
        };
        runtime.block_on(async {
            let mut result = result;
            while let Some(ack) = pending.next().await {
                result = result.and(ack.map(|_| ()).map_err(sftp_error));
            }
            result?;
            if self.fsync {
                self.raw.fsync(handle).await.map_err(sftp_error)?;
            }
            Ok(())
        })
    }
}

// Short DATA packets are legal even in the middle of a file. Fill the missing
// range before yielding the next queued offset, stopping only on SSH_FX_EOF.
async fn read_chunk(
    raw: Arc<RawSftpSession>,
    handle: Arc<str>,
    offset: u64,
    size: u32,
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while bytes.len() < size as usize {
        let len = size - bytes.len() as u32;
        match raw.read(&*handle, offset + bytes.len() as u64, len).await {
            Ok(data) if !data.data.is_empty() && data.data.len() <= len as usize => {
                if bytes.is_empty() {
                    bytes = data.data;
                } else {
                    bytes.extend(data.data);
                }
            }
            Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
            Err(Error::Status(s)) if s.status_code == StatusCode::Eof => break,
            Err(error) => return Err(sftp_error(error)),
        }
    }
    Ok(bytes)
}

struct Reader {
    chunks: BoxStream<'static, io::Result<Vec<u8>>>,
    current: io::Cursor<Vec<u8>>,
    size: u32,
    handle: Option<String>,
    raw: Arc<RawSftpSession>,
    runtime: Arc<Runtime>,
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.current.position() == self.current.get_ref().len() as u64 {
            if self.handle.is_none() {
                return Ok(0);
            }
            let next = self.runtime.block_on(self.chunks.next()).transpose();
            if !matches!(&next, Ok(Some(data)) if data.len() == self.size as usize) {
                self.chunks = stream::empty().boxed();
                if let Some(handle) = self.handle.take() {
                    self.runtime
                        .block_on(self.raw.close(handle))
                        .map_err(sftp_error)?;
                }
            }
            self.current = io::Cursor::new(next?.unwrap_or_default());
        }
        self.current.read(buf)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            let raw = self.raw.clone();
            self.runtime.spawn(async move {
                let _ = raw.close(handle).await;
            });
        }
    }
}

#[cfg(test)]
mod tests;
