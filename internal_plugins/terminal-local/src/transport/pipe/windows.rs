use super::{LocalPipe, Path, Stream, io};
use tokio::net::windows::named_pipe;

pub(super) struct NamedPipe;

impl LocalPipe for NamedPipe {
    const NAME: &'static str = "Named pipe";
    const PREFIX: &'static str = r"\\.\pipe\";
    const TAG: &'static str = "PIPE";

    async fn connect(path: &Path) -> io::Result<Box<dyn Stream>> {
        let name = path
            .to_str()
            .and_then(|s| s.strip_prefix(Self::PREFIX))
            .filter(|s| !s.is_empty() && !s.contains(['\\', '/']) && *s != ".." && *s != ".")
            .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(Box::new(
            named_pipe::ClientOptions::new().open(format!("{}{name}", Self::PREFIX))?,
        ))
    }
}

#[cfg(test)]
impl NamedPipe {
    pub(super) async fn pair() -> (Box<dyn Stream>, named_pipe::NamedPipeServer) {
        let name = format!("{}itinavis-test-{}", Self::PREFIX, std::process::id());
        let server = named_pipe::ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)
            .unwrap();
        let client = super::connect(Path::new(&name)).await.unwrap();
        server.connect().await.unwrap();
        (client, server)
    }
}
