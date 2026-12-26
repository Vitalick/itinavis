use super::{Path, PathBuf, ShellPaths, reported_path};
use std::path::{Component, Prefix};

pub(super) struct WindowsPaths;

impl ShellPaths for WindowsPaths {
    fn network_path(path: &Path) -> bool {
        !matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }

    fn reported_path(path: &str) -> Option<PathBuf> {
        let path = path.strip_prefix('/').unwrap_or(path);
        if !matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
        {
            return None;
        }
        Some(PathBuf::from(path.replace('/', "\\")))
    }

    fn posix_change_dir(_: &Path) -> Option<Vec<u8>> {
        None
    }

    fn query_path(path: &str) -> Option<PathBuf> {
        // MSYS and Git Bash use /c/path, WSL uses /mnt/c/path.
        if path.starts_with('/') && !path.starts_with("//") {
            return Self::wsl_path(&format!("/mnt{path}"));
        }
        reported_path(path)
    }

    fn powershell_path(path: &str) -> Option<PathBuf> {
        if path.starts_with(r"\\") && !path.contains(char::is_control) {
            let mut parts = Path::new(path).components();
            if let Some(Component::Prefix(prefix)) = parts.next()
                && let Prefix::UNC(server, share) = prefix.kind()
                && !server.is_empty()
                && !share.is_empty()
                && !path.split(['/', '\\']).any(|s| matches!(s, "." | ".."))
            {
                // Only used after an explicit confirmation, never for auto-follow.
                return Some(path.into());
            }
            return None;
        }
        reported_path(path)
    }

    fn wsl_path(path: &str) -> Option<PathBuf> {
        // Only explicit drive mounts. Never guess a distribution or network share.
        let path = path.strip_prefix("/mnt/")?;
        let (drive, tail) = path.split_once('/').unwrap_or((path, ""));
        if drive.len() != 1
            || !drive.as_bytes()[0].is_ascii_alphabetic()
            || tail.contains(['\\', ':'])
        {
            return None;
        }
        reported_path(&format!("{}:/{tail}", drive.to_ascii_uppercase()))
    }
}
