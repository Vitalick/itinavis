//! A read-only shortcut for metadata on ordinary SSH/SFTP sessions. The
//! command never contains user data. Shells without POSIX read or servers
//! without GNU find can use the normal SFTP traversal instead.
use super::{ChannelMsg, ConnectError, Connection, channel_policy};
use itinavis_ssh_api::channel::{TREE_LIMIT, TREE_PATH_LIMIT};
use std::{io, time::Duration};
use tokio::time::{Instant, sleep, sleep_until, timeout};

const INVENTORY: &str =
    r#"IFS= read -r path && LC_ALL=C find -P "$path" -printf '%y\0%s\0%T@\0%P\0'"#;

fn input(path: &str) -> io::Result<Vec<u8>> {
    if path.len() > TREE_PATH_LIMIT
        || !path.starts_with('/')
        || path.contains(['\0', '\r', '\n', '\\'])
        || path != "/" && path[1..].split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut line = path.as_bytes().to_vec();
    line.push(b'\n');
    Ok(line)
}

// Keep the same future pinned while polling cancellation, including during
// channel setup and on an idle remote. Never resubmit the command.
async fn checked<T>(
    work: impl Future<Output = Result<T, ConnectError>>,
    deadline: Instant,
    check: &dyn Fn() -> io::Result<()>,
) -> Result<T, ConnectError> {
    let mut work = std::pin::pin!(work);
    loop {
        check()?;
        tokio::select! {
            biased;
            _ = sleep_until(deadline) => return Err(io::Error::from(io::ErrorKind::TimedOut).into()),
            _ = sleep(Duration::from_millis(80)) => (),
            result = &mut work => return result,
        }
    }
}

impl Connection {
    /// Stream one inventory over a fresh, unprivileged exec channel. The
    /// caller must discard all bytes unless the entire request succeeds.
    pub fn stream_tree(
        &self,
        path: &str,
        check: &dyn Fn() -> io::Result<()>,
        mut emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), ConnectError> {
        let line = input(path)?;
        channel_policy::exec()?;
        self.runtime.block_on(async {
            let deadline = Instant::now() + Duration::from_secs(30);
            let mut channel = checked(
                async { Ok(self.ssh.channel_open_session().await?) },
                deadline,
                check,
            )
            .await?;
            let request = async {
                channel.exec(true, INVENTORY.as_bytes()).await?;
                let mut started = false;
                let mut eof = false;
                let mut success = false;
                let mut left = TREE_LIMIT;
                while let Some(message) = channel.wait().await {
                    match message {
                        ChannelMsg::Success if !started => {
                            started = true;
                            channel.data(line.as_slice()).await?;
                            channel.eof().await?;
                        }
                        ChannelMsg::Data { data } if started && !eof => {
                            left = left
                                .checked_sub(data.len())
                                .ok_or_else(|| io::Error::from(io::ErrorKind::FileTooLarge))?;
                            emit(&data)?;
                        }
                        ChannelMsg::Eof if started => eof = true,
                        ChannelMsg::ExitStatus { exit_status: 0 } if started => success = true,
                        ChannelMsg::WindowAdjusted { .. } => {}
                        ChannelMsg::Close => break,
                        // This protocol has no usable partial results. Treat
                        // stderr, signals and failed exits as a fallback.
                        _ => return Err(ConnectError::Rejected("find")),
                    }
                }
                if !success || !eof || left == TREE_LIMIT {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
                }
                Ok(())
            };
            let result = checked(request, deadline, check).await;
            let _ = timeout(Duration::from_secs(1), channel.close()).await;
            result
        })
    }

    // The test transport builds the SFTP provider directly, without a DLL.
    #[cfg(test)]
    pub(crate) fn tree(
        &self,
        path: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.stream_tree(path, check, emit).map_err(|e| match e {
            ConnectError::Io(error) => error,
            other => io::Error::other(other),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_one_literal_line_on_stdin() {
        for path in ["/", "/-name", "/dir with spaces/ $HOME; '\"\u{2603} $(id) "] {
            assert_eq!(input(path).unwrap(), format!("{path}\n").as_bytes());
        }
        for path in [
            "", "file", "//root", "/../root", "/x/./y", "/x/", "/x\ny", "/x\r", "/x\0",
        ] {
            assert_eq!(input(path).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[tokio::test]
    async fn cancellation_interrupts_an_idle_operation() {
        let polled = std::cell::Cell::new(false);
        let result = checked::<()>(
            std::future::pending(),
            Instant::now() + Duration::from_secs(10),
            &|| {
                if polled.replace(true) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            },
        )
        .await;
        assert!(
            matches!(result, Err(ConnectError::Io(e)) if e.kind() == io::ErrorKind::Interrupted)
        );
    }
}
