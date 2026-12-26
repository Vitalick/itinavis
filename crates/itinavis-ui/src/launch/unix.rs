use std::{io, os::unix::fs::PermissionsExt, process::Command};

pub(super) fn private_directory() -> io::Result<tempfile::TempDir> {
    tempfile::Builder::new()
        .prefix("itinavis-open-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
}

pub(super) fn spawn(command: &mut Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(super) fn check_trash(result: std::process::Output) -> io::Result<()> {
    if result.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&result.stderr);
    Err(io::Error::other(if message.trim().is_empty() {
        result.status.to_string()
    } else {
        message.trim().to_owned()
    }))
}
