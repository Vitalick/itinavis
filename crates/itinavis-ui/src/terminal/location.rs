use super::*;
use ring::rand::{SecureRandom, SystemRandom};
use std::time::Duration;

/// An explicit request on a shell without a prompt hook. The random tag lets
/// us distinguish its answer from an earlier request or ordinary OSC traffic.
pub(super) struct Query {
    pub(super) token: String,
    pub(super) reply: async_channel::Sender<bool>,
    powershell: bool,
}

impl Query {
    fn new(powershell: bool) -> Option<(Self, async_channel::Receiver<bool>)> {
        let mut bytes = [0; 16];
        SystemRandom::new().fill(&mut bytes).ok()?;
        let token = format!("cwd-{:032x};", u128::from_le_bytes(bytes));
        let (reply, result) = async_channel::bounded(1);
        Some((
            Self {
                token,
                reply,
                powershell,
            },
            result,
        ))
    }

    fn command(&self) -> String {
        if self.powershell {
            format!(
                "if ($PWD.Provider.Name -eq 'FileSystem') {{ [Console]::Write([string][char]27+']777;{}'+[uri]::EscapeDataString($PWD.ProviderPath)+[char]7) }}",
                self.token
            )
        } else {
            format!(r#"printf '\033]777;{}%s\007' "$PWD""#, self.token)
        }
    }

    pub(super) fn parse(&self, value: &str, dir: &Directory) -> Option<PathBuf> {
        let raw = value.strip_prefix(&self.token)?;
        if self.powershell {
            local::powershell_path(&percent_decode_str(raw).decode_utf8().ok()?)
        } else if dir.wsl {
            local::wsl_path(raw)
        } else if dir.local {
            // MSYS and Git Bash use /c/path, WSL uses /mnt/c/path.
            #[cfg(windows)]
            if raw.starts_with('/') && !raw.starts_with("//") {
                return local::wsl_path(&format!("/mnt{raw}"));
            }
            local::reported_path(raw)
        } else {
            absolute(raw)
        }
    }
}

impl Shell {
    fn allow_directory_command(&self) -> bool {
        self.running()
            && !self.locked()
            && self.has_files()
            && !self.loading_files
            && !self.parser.screen().alternate_screen()
    }
}

#[cfg(test)]
pub(crate) fn assert_posix_directories(tty: impl Session) {
    let output = tty.output();
    let mut parser = vt100::Parser::new_with_callbacks(24, 80, 0, Directory::default());
    for expected in ["/tmp", "/usr", "/usr/bin"] {
        tty.send(change_dir(Path::new(expected)).unwrap()).unwrap();
        let (query, rx) = Query::new(false).unwrap();
        let command = query.command();
        parser.callbacks_mut().query = Some(query);
        tty.send(format!("{command}\r").into_bytes()).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(8);
        loop {
            if let Ok(bytes) = output.try_recv() {
                parser.process(&bytes);
                if let Ok(success) = rx.try_recv() {
                    assert!(success);
                    assert_eq!(
                        parser.callbacks().path.as_deref(),
                        Some(Path::new(expected))
                    );
                    break;
                }
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                std::time::Instant::now() < until,
                "No folder report for {expected}"
            );
        }
    }
}

impl Workspace {
    pub(crate) fn query_terminal_folder(
        &mut self,
        id: PaneId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shell) = self.files.get(&id).and_then(|s| s.shell.clone()) else {
            return;
        };
        let view = shell.read(cx);
        let powershell = view
            .local
            .as_ref()
            .is_some_and(|l| local::is_powershell(l.command.program()));
        let supported = view.local.as_ref().is_none_or(|l| {
            powershell
                || view.parser.callbacks().wsl
                || l.command
                    .program()
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| matches!(name, "bash" | "sh" | "zsh" | "fish"))
        });
        if !view.allow_directory_command() || !supported {
            self.notice = Some(label("terminal.layout.use_panel"));
            cx.notify();
            return;
        }
        let Some((query, result)) = Query::new(powershell) else {
            self.notice = Some(label("terminal.layout.use_panel"));
            cx.notify();
            return;
        };
        let command = query.command();
        let kind = if powershell {
            "PowerShell"
        } else {
            "POSIX (sh, bash, zsh)"
        };
        let description = format!(
            "{} · {kind}\n\n{command}",
            label("terminal.directory.confirm_query")
        );
        self.confirm_directory_command(
            id,
            shell,
            description,
            win,
            cx,
            move |_, shell, win, cx| {
                let epoch = shell.read(cx).epoch;
                let timeout = query.reply.clone();
                shell.update(cx, |s, cx| {
                    s.send(format!("{command}\r").into_bytes(), cx);
                    if s.error.is_none() {
                        s.parser.callbacks_mut().query = Some(query);
                        s.loading_files = true;
                    }
                });
                cx.notify();
                if !shell.read(cx).loading_files {
                    return;
                }
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    timeout.close();
                })
                .detach();
                let shell = shell.downgrade();
                cx.spawn_in(win, async move |w, cx| {
                    let success = result.recv().await.unwrap_or(false);
                    let _ = w.update_in(cx, |w, win, cx| {
                        let Some(shell) = shell.upgrade() else { return };
                        if w.files.get(&id).and_then(|s| s.shell.as_ref()) != Some(&shell) {
                            return;
                        }
                        shell.update(cx, |s, _| {
                            s.parser.callbacks_mut().query = None;
                            s.loading_files = false;
                        });
                        cx.notify();
                        if w.active != id || shell.read(cx).epoch != epoch || w.locked(id, cx) {
                            return;
                        }
                        if success && matches!(shell.read(cx).reported_folder(), Ok(Some(_))) {
                            w.open_linked_files(id, win, cx);
                        } else {
                            w.notice = Some(label("terminal.layout.use_panel"));
                        }
                    });
                })
                .detach();
            },
        );
    }

    pub(crate) fn terminal_to_pane(
        &mut self,
        id: PaneId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.terminal_target(id, cx) else {
            return;
        };
        self.activate(id, cx);
        let shell = self.files[&id].shell.clone().unwrap();
        let view = shell.read(cx);
        let pane = self.files[&target].pane.read(cx);
        let path = pane.folder().host_folder().path;
        let command = match &view.local {
            Some(local) => local.change_dir(&path),
            None => change_dir(&path),
        };
        let Some(bytes) = command.filter(|_| !pane.is_computer() && view.allow_directory_command())
        else {
            self.notice = Some(label("terminal.directory.cannot_cd"));
            cx.notify();
            return;
        };
        let description = format!(
            "{}\n\n{}",
            label("terminal.directory.confirm_cd"),
            String::from_utf8_lossy(&bytes).trim_end()
        );
        self.confirm_directory_command(
            id,
            shell,
            description,
            win,
            cx,
            move |w, shell, win, cx| {
                if w.terminal_target(id, cx) == Some(target)
                    && w.files[&target].pane.read(cx).folder().host_folder().path == path
                {
                    shell.update(cx, |s, cx| s.send(bytes, cx));
                    w.select_tab(id, win, cx);
                }
            },
        );
    }

    fn confirm_directory_command(
        &self,
        id: PaneId,
        shell: Entity<Shell>,
        description: String,
        win: &mut Window,
        cx: &mut Context<Self>,
        send: impl FnOnce(&mut Self, Entity<Shell>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let owner = cx.weak_entity();
        let epoch = shell.read(cx).epoch;
        let send = std::rc::Rc::new(std::cell::RefCell::new(Some(send)));
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let shell = shell.clone();
            let send = send.clone();
            dialog
                .confirm()
                .title(label("terminal.directory.directory_command"))
                .description(description.clone())
                .footer(commands::buttons("command.dispatch.run_command"))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        if w.active == id
                            && w.files.get(&id).and_then(|s| s.shell.as_ref()) == Some(&shell)
                            && shell.read(cx).epoch == epoch
                            && shell.read(cx).allow_directory_command()
                            && let Some(send) = send.borrow_mut().take()
                        {
                            send(w, shell.clone(), win, cx);
                        }
                    });
                    true
                })
        });
    }
}
