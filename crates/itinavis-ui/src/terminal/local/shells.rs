//! Keep the saved program key separate from the name shown on a tab.
//! A restored SHELL key must still resolve through the user's login shell.
use std::path::{Path, PathBuf};

#[cfg(any(unix, test))]
mod unix;
#[cfg(any(windows, test))]
mod windows;

#[cfg(unix)]
use unix::Unix as System;
#[cfg(windows)]
use windows::Windows as System;

trait ShellPrograms {
    const PREVIEW_IN_MENU: bool;
    fn discover(programs: &mut Programs);
    fn title(key: &str, path: Option<&Path>) -> String;
}

#[derive(Default)]
struct Programs(Vec<(String, PathBuf)>);

impl Programs {
    fn add(&mut self, key: &str, path: PathBuf) {
        if path.is_absolute() && path.is_file() && !self.0.iter().any(|(_, p)| p == &path) {
            self.0.push((key.to_owned(), path));
        }
    }

    fn add_from_path(&mut self, names: &[&str]) {
        let Some(paths) = std::env::var_os("PATH") else {
            return;
        };
        for name in names {
            if let Some(path) = std::env::split_paths(&paths)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(name))
                .find(|path| path.is_file())
            {
                self.add(name, path);
            }
        }
    }
}

pub(super) fn programs() -> Vec<(String, PathBuf)> {
    let mut list = Programs::default();
    System::discover(&mut list);
    list.0
}

pub(super) fn title(key: &str, path: Option<&Path>) -> String {
    System::title(key, path)
}

pub(super) const PREVIEW_IN_MENU: bool = System::PREVIEW_IN_MENU;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_program_keys_have_shell_specific_titles() {
        for (path, title) in [
            ("/bin/zsh", "zsh"),
            ("/bin/bash", "bash"),
            ("/opt/a.b", "a.b"),
        ] {
            assert_eq!(unix::Unix::title("SHELL", Some(Path::new(path))), title);
        }
        for key in [
            "Windows PowerShell",
            "PowerShell 7",
            "CMD",
            "Git Bash",
            "WSL",
        ] {
            assert_eq!(windows::Windows::title(key, None), key);
        }
        assert_eq!(windows::Windows::title("pwsh.exe", None), "PowerShell 7");
    }
}
