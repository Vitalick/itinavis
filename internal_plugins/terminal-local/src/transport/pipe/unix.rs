use super::{LocalPipe, Path, Stream, io};
use tokio::net::UnixStream;

pub(super) struct UnixSocket;

impl LocalPipe for UnixSocket {
    const NAME: &'static str = "Unix socket";
    const PREFIX: &'static str = "/";
    const TAG: &'static str = "UNIX";

    async fn connect(path: &Path) -> io::Result<Box<dyn Stream>> {
        if !path.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Box::new(UnixStream::connect(path).await?))
    }
}

#[cfg(test)]
impl UnixSocket {
    pub(super) async fn pair() -> (Box<dyn Stream>, UnixStream) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("socket");
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let client = super::connect(&path).await.unwrap();
        (client, listener.accept().await.unwrap().0)
    }
}
