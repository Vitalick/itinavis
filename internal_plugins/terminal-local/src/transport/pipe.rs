use super::Stream;
use std::{io, path::Path};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::UnixSocket as Platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::NamedPipe as Platform;

trait LocalPipe {
    const NAME: &'static str;
    const PREFIX: &'static str;
    const TAG: &'static str;

    async fn connect(path: &Path) -> io::Result<Box<dyn Stream>>;
}

/// Stable protocol name used in saved terminal tabs.
pub const PIPE_NAME: &str = Platform::NAME;
pub const PIPE_PREFIX: &str = Platform::PREFIX;
pub const PIPE_TAG: &str = Platform::TAG;

pub(super) async fn connect(path: &Path) -> io::Result<Box<dyn Stream>> {
    Platform::connect(path).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn local_pipe_rejects_relative_paths() {
        for path in ["", ".", "..", "relative/name"] {
            let result = connect(Path::new(path)).await;
            assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::InvalidInput));
        }
    }

    #[tokio::test]
    async fn local_pipe_exchanges_raw_bytes() {
        let (mut client, mut server) = Platform::pair().await;
        client.write_all(b"a\xff").await.unwrap();
        let mut bytes = [0; 2];
        server.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"a\xff");
        server.write_all(b"\x00b").await.unwrap();
        client.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"\x00b");
    }
}
