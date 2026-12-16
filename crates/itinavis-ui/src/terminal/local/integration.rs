use super::*;
use ring::rand::{SecureRandom, SystemRandom};

pub(in crate::terminal) fn is_powershell(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| {
            stem.eq_ignore_ascii_case("powershell") || stem.eq_ignore_ascii_case("pwsh")
        })
}

// Keep the original prompt's status-sensitive first statement first. No command
// is injected into the interactive input stream or written to a user's profile.
fn prompt(token: &str) -> String {
    format!(
        "$global:__ItinavisOriginalPrompt=$function:prompt; \
         function global:prompt {{ \
           $text=& $global:__ItinavisOriginalPrompt; \
           $folder=if ($PWD.Provider.Name -eq 'FileSystem') {{ $PWD.ProviderPath }} else {{ '-' }}; \
           [Console]::Write([string][char]27+']777;{token}'+[uri]::EscapeDataString([string]$folder)+[char]7); \
           $text \
         }}"
    )
}

impl Launch {
    pub(super) fn open(&self) -> io::Result<(Terminal, Option<String>)> {
        let mut token = None;
        let integrated;
        let command = if let Some(id) = &self.addon {
            // Duplicating a terminal starts a fresh process with the current
            // settings, even if the original session predates Apply.
            integrated = self
                .command
                .clone()
                .plugin_settings(itinavis_plugins::settings_json(id));
            &integrated
        } else if self.integration && is_powershell(self.command.program()) {
            let mut random = [0; 16];
            SystemRandom::new()
                .fill(&mut random)
                .map_err(|_| io::Error::other("PowerShell session ID unavailable"))?;
            let key = format!("itinavis;{:032x};", u128::from_le_bytes(random));
            let script = prompt(&key);
            token = Some(key);
            integrated = self.command.clone().args(["-NoExit", "-Command", &script]);
            &integrated
        } else {
            &self.command
        };
        Ok((Terminal::open(command, &self.cwd, self.emulation)?, token))
    }
}

pub(in crate::terminal) fn powershell_path(path: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    if path.starts_with(r"\\") && !path.contains(char::is_control) {
        use std::path::{Component, Prefix};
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

pub(in crate::terminal) fn wsl_path(path: &str) -> Option<PathBuf> {
    // Map only explicit Windows drive mounts. Never treat a Linux root as a
    // path on the current Windows drive or guess a distribution/network share.
    let path = path.strip_prefix("/mnt/")?;
    let (drive, tail) = path.split_once('/').unwrap_or((path, ""));
    if drive.len() != 1 || !drive.as_bytes()[0].is_ascii_alphabetic() || tail.contains(['\\', ':'])
    {
        return None;
    }
    reported_path(&format!("{}:/{tail}", drive.to_ascii_uppercase()))
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        Command, Directory, Emulation, Path, PathBuf, Session, Terminal, is_powershell,
        network_path, powershell_path, programs, prompt, wsl_path,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn integration_accepts_only_the_launch_token_and_mapped_filesystem_paths() {
        let directory = Directory {
            host: Some("pc".to_owned()),
            local: true,
            powershell: Some("itinavis;abcdef;".to_owned()),
            ..Default::default()
        };
        let mut parser = vt100::Parser::new_with_callbacks(10, 80, 0, directory);
        parser.process(b"\x1b]7;file:///D:/bad\x07\x1b]9;9;D:\\bad\x07");
        parser.process(b"\x1b]777;itinavis;another;D:\\bad\x07");
        assert!(parser.callbacks().path.is_none());
        parser.process(b"\x1b]777;itinavis;abc");
        parser.process(b"def;D%3A%5C%23%25%20%2B%3B\x07");
        assert_eq!(parser.callbacks().path, Some(PathBuf::from(r"D:\#% +;")));
        parser.process(b"\x1b]777;itinavis;abcdef;\x07");
        assert!(parser.callbacks().stale);
        assert!(parser.callbacks().path.is_none());
        assert_eq!(
            wsl_path("/mnt/e/Мои файлы"),
            Some(PathBuf::from(r"E:\Мои файлы"))
        );
        for invalid in [
            "/mnt/d/../x",
            "/mnt/custom/share",
            "/home/user",
            "//unc/share",
        ] {
            assert!(wsl_path(invalid).is_none());
        }
        let unc = powershell_path(r"\\server\share\another").unwrap();
        assert!(network_path(&unc));
        assert!(powershell_path(r"\\.\pipe\bad").is_none());
        assert!(powershell_path(r"\\?\GLOBALROOT\Device").is_none());
        assert!(powershell_path(r"HKCU:\").is_none());
    }

    // Exercise the real transport. Disable test history and never read/write
    // the user's profile. Keep PSReadLine loaded where available.
    #[test]
    fn windows_powershell_and_pwsh_report_each_prompt_over_conpty() {
        let temp = tempfile::tempdir().unwrap();
        let name = "Папка +#%;[1]";
        let child = temp.path().join(name);
        let nested = child.join("a'b\u{2019}c");
        std::fs::create_dir(&child).unwrap();
        std::fs::create_dir(&nested).unwrap();
        let mut tested = false;
        for (title, path) in programs()
            .into_iter()
            .filter(|(_, path)| is_powershell(path))
        {
            tested = true;
            let setup = "if (Get-Module PSReadLine) { Set-PSReadLineOption -HistorySaveStyle SaveNothing }; \
                function global:prompt { 'CUSTOM/' + $LASTEXITCODE + '> ' }; ";
            let script = format!("{setup}{}", prompt("itinavis;test;"));
            let launch = super::super::Defaults::default().launch(
                title.clone(),
                path.clone(),
                temp.path().to_owned(),
            );
            let command =
                Command::new(path).args(["-NoLogo", "-NoProfile", "-NoExit", "-Command", &script]);
            let terminal = Terminal::open(&command, temp.path(), Emulation::Xterm256).unwrap();
            let output = terminal.output();
            let mut parser = vt100::Parser::new_with_callbacks(
                24,
                80,
                0,
                Directory {
                    powershell: Some("itinavis;test;".into()),
                    local: true,
                    ..Default::default()
                },
            );
            let mut wait_for = |expected: Option<&Path>, text: &str| {
                // TEMP can use an 8.3 alias while PowerShell 7 reports the long name.
                let expected = expected.map(|path| path.canonicalize().unwrap());
                let start = Instant::now();
                loop {
                    if let Ok(bytes) = output.try_recv() {
                        parser.process(&bytes);
                        let replies = std::mem::take(&mut parser.callbacks_mut().replies);
                        if !replies.is_empty() {
                            terminal.send(replies).unwrap();
                        }
                        let reported = parser.callbacks().path.as_deref();
                        let matches = match (reported, expected.as_deref()) {
                            (Some(actual), Some(wanted)) => {
                                actual.canonicalize().is_ok_and(|actual| {
                                    actual.as_os_str().eq_ignore_ascii_case(wanted.as_os_str())
                                })
                            }
                            (None, None) => true,
                            _ => false,
                        };
                        if matches && parser.screen().contents().contains(text) {
                            return;
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    assert!(
                        start.elapsed() < Duration::from_secs(12),
                        "{title}: expected {expected:?}; got {:?}, {}",
                        parser.callbacks().path,
                        parser.screen().contents()
                    );
                }
            };
            wait_for(Some(temp.path()), "CUSTOM/");
            terminal
                .send(
                    format!("$global:LASTEXITCODE=17; Push-Location -LiteralPath '{name}'\r")
                        .into_bytes(),
                )
                .unwrap();
            wait_for(Some(&child), "CUSTOM/17>");
            terminal.send(launch.change_dir(&nested).unwrap()).unwrap();
            wait_for(Some(&nested), "CUSTOM/17>");
            terminal.send(b"Pop-Location\r".to_vec()).unwrap();
            wait_for(Some(temp.path()), "CUSTOM/17>");
            terminal.send(b"Push-Location HKCU:\\\r".to_vec()).unwrap();
            wait_for(None, "CUSTOM/17>");
            terminal.send(b"Pop-Location\r".to_vec()).unwrap();
            wait_for(Some(temp.path()), "CUSTOM/17>");
            terminal.send(b"exit 0\r".to_vec()).unwrap();
        }
        assert!(tested, "Windows PowerShell not found");
    }
}
