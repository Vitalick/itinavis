use std::{
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

#[cfg(not(windows))]
mod unix;
#[cfg(not(windows))]
use unix::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;

trait LocalShell {
    fn execute(text: &str, cwd: &Path) -> io::Result<String>;
    fn ssh_path(path: String) -> String;
}

pub(super) fn execute(text: &str, cwd: &Path) -> io::Result<String> {
    Native::execute(text, cwd)
}

pub(super) fn ssh_path(path: String) -> String {
    Native::ssh_path(path)
}

fn capture(mut command: Command, cwd: &Path) -> io::Result<String> {
    let (mut output, writer) = io::pipe()?;
    let mut child = command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()?;
    drop(command);
    // Keep draining after the display limit so the process cannot block on a full pipe.
    let mut bytes = Vec::new();
    let read = output
        .by_ref()
        .take(16384)
        .read_to_end(&mut bytes)
        .and_then(|_| io::copy(&mut output, &mut io::sink()));
    let status = child.wait()?;
    let mut result = String::from_utf8_lossy(&bytes).into_owned();
    if read? > 0 {
        result.push_str("\n…");
    }
    if result.trim().is_empty() || !status.success() {
        result.push_str(&status.to_string());
    }
    Ok(result)
}
