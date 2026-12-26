use serde::de::DeserializeOwned;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

#[cfg(not(windows))]
mod portable;
#[cfg(windows)]
mod windows;

struct Rclone;

trait RcloneCommand {
    fn validate(path: &Path) -> io::Result<()>;
    fn command(path: &Path) -> Command;
}

pub(super) struct Program {
    path: PathBuf,
    #[cfg(test)]
    pub(super) config: Option<PathBuf>,
}

impl Program {
    pub(super) fn locate() -> io::Result<Self> {
        let path = if let Some(value) = std::env::var_os("ITINAVIS_RCLONE") {
            Some(PathBuf::from(value))
        } else {
            // Search explicit absolute PATH entries only. Never resolve from
            // the active file panel or use a command shell / script launcher.
            let name = format!("rclone{}", std::env::consts::EXE_SUFFIX);
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .map(|dir| dir.join(&name))
                .find(|path| path.is_absolute() && path.is_file())
        };
        let path = path
            .filter(|path| path.is_absolute() && path.is_file())
            .ok_or_else(|| {
                io::Error::new(
                    ErrorKind::NotFound,
                    "rclone not found in PATH or ITINAVIS_RCLONE",
                )
            })?;
        Rclone::validate(&path)?;
        Ok(Self {
            path,
            #[cfg(test)]
            config: None,
        })
    }

    fn command(&self, action: &str) -> Command {
        let mut cmd = Rclone::command(&self.path);
        #[cfg(test)]
        if let Some(config) = &self.config {
            cmd.arg("--config").arg(config);
            for (name, _) in std::env::vars_os() {
                if name
                    .to_string_lossy()
                    .to_ascii_uppercase()
                    .starts_with("RCLONE_")
                {
                    cmd.env_remove(name);
                }
            }
        }
        cmd.args([
            action,
            "--ask-password=false",
            "--stats=0",
            "--retries=1",
            "--low-level-retries=1",
            "--contimeout=15s",
            "--timeout=45s",
            "--copy-links=false",
            "--links=false",
            "--rc=false",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        cmd
    }

    pub(super) fn json<T: DeserializeOwned>(
        &self,
        address: &str,
        options: &[&str],
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<T> {
        let mut cmd = self.command("lsjson");
        cmd.arg("--no-mimetype")
            .args(options)
            .arg("--")
            .arg(address);
        Self::collect(&mut cmd, check)
    }

    pub(super) fn remotes(&self) -> io::Result<Vec<super::Remote>> {
        let mut cmd = self.command("listremotes");
        let mut remotes: Vec<super::Remote> = Self::collect(cmd.arg("--json"), &|| Ok(()))?;
        remotes.retain(|r| {
            super::validate_mount(&r.name, "").is_ok()
                && !r.backend.is_empty()
                && r.backend.len() <= 128
                && r.backend
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_ .".contains(&c))
        });
        remotes.sort_by_cached_key(|r| (r.backend.to_lowercase(), r.name.to_lowercase()));
        Ok(remotes)
    }

    fn collect<T: DeserializeOwned>(
        cmd: &mut Command,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<T> {
        const MAX_BYTES: u64 = 64 * 1024 * 1024;
        check()?;
        let (mut child, stdout) = Running::spawn(cmd)?;
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("rclone-list".into())
            .spawn(move || {
                let mut data = Vec::new();
                let result = stdout
                    .take(MAX_BYTES + 1)
                    .read_to_end(&mut data)
                    .map(|_| data);
                let _ = tx.send(result);
            })?;
        let bytes = loop {
            check()?;
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(data) => break data?,
                Err(RecvTimeoutError::Disconnected) => return Err(ErrorKind::BrokenPipe.into()),
                Err(RecvTimeoutError::Timeout) => (),
            }
        };
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "rclone result exceeds 64 MiB",
            ));
        }
        child.finish()?;
        check()?;
        serde_json::from_slice(&bytes)
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "Invalid rclone listing"))
    }

    pub(super) fn cat(
        &self,
        parent: &str,
        name: &str,
        size: u64,
        preview: bool,
    ) -> io::Result<Box<dyn Read + Send>> {
        if size == 0 {
            return Ok(Box::new(io::empty()));
        }
        let mut cmd = self.command("cat");
        cmd.args(["--files-from-raw", "-", "--max-depth=1", "--no-traverse"])
            .stdin(Stdio::piped());
        if preview {
            cmd.arg("--count").arg(size.to_string());
        }
        let (mut child, stdout) = Running::spawn(cmd.arg("--").arg(parent))?;
        let mut stdin = child.0.stdin.take().ok_or(ErrorKind::BrokenPipe)?;
        writeln!(stdin, "{name}")?;
        drop(stdin);
        Ok(Box::new(Stream {
            child: Some(child),
            stdout,
            remaining: size,
        }))
    }
}

/// A dropped preview or cancelled listing must reap its child process.
struct Running(Child);

impl Running {
    fn spawn(command: &mut Command) -> io::Result<(Self, ChildStdout)> {
        let mut child = Self(command.spawn()?);
        let stdout = child.0.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        Ok((child, stdout))
    }

    fn finish(&mut self) -> io::Result<()> {
        let status: ExitStatus = self.0.wait()?;
        if status.success() {
            return Ok(());
        }
        let kind = match status.code() {
            Some(3 | 4) => ErrorKind::NotFound,
            Some(5) => ErrorKind::ConnectionAborted,
            _ => ErrorKind::Other,
        };
        Err(io::Error::new(
            kind,
            format!("rclone request failed ({status})"),
        ))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

struct Stream {
    child: Option<Running>,
    stdout: ChildStdout,
    remaining: u64,
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.child.is_none() {
            return Ok(0);
        }
        let size = self.remaining.min(buf.len() as u64) as usize;
        let n = self.stdout.read(&mut buf[..size])?;
        self.remaining -= n as u64;
        if n == 0 || self.remaining == 0 {
            let mut child = self.child.take().ok_or(ErrorKind::BrokenPipe)?;
            if self.stdout.read(&mut [0])? > 0 {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "rclone object grew while reading",
                ));
            }
            child.finish()?;
            if self.remaining != 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
        }
        Ok(n)
    }
}

#[test]
fn rclone_uses_the_validated_binary_directly() {
    let path = std::env::current_exe().unwrap();
    Rclone::validate(&path).unwrap();
    let command = Rclone::command(&path);
    assert_eq!(command.get_program(), path.as_os_str());
    assert_eq!(command.get_args().len(), 0);
}
