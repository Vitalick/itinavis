//! Exercise linked SSH/SFTP navigation and remote quick preview.
use super::*;

impl Guide {
    pub(super) async fn highlights(&self, cx: &mut AsyncApp, web: &Connection, remote: &Location) {
        let options = WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        };
        let folder = remote.clone();
        let opened = cx.update(|cx| {
            gpui_kit::open_window(options, cx, move |win, cx| {
                let workspace =
                    cx.new(|cx| Workspace::open_workspace(folder.clone(), true, win, cx));
                workspace.update(cx, |w, cx| {
                    let scope = w.files[&0].bookmarks.clone();
                    w.install_channels(
                        0,
                        Live::for_test("Web", folder),
                        scope,
                        None::<itinavis_ssh::Terminal>,
                        win,
                        cx,
                    );
                    w.select_tab(0, win, cx);
                });
                workspace
            })
        });
        let (window, workspace) = opened.await.unwrap();
        let guide = Self {
            window,
            workspace,
            output: self.output.clone(),
        };
        guide.resize(cx, 1060., 560.).await;
        guide.preview_remote(cx, remote).await;
        guide.linked_folders(cx, web, remote).await;
    }

    async fn preview_remote(&self, cx: &mut AsyncApp, remote: &Location) {
        let select = |name: &str, cx: &mut AsyncApp| {
            let path = remote.source.child(&remote.path, name.as_ref()).unwrap();
            self.act(cx, |win, cx| win.click(Arc::<Path>::from(path), cx));
        };
        select("release.txt", cx);
        self.shot(cx, "preview-selection");
        self.act(cx, |win, cx| win.press("ctrl-q", cx));
        wait(cx, 650).await;
        self.shot(cx, "preview-file");
        self.act(cx, |_, cx| {
            assert!(self.workspace.read(cx).preview.is_some())
        });
        select("status.txt", cx);
        wait(cx, 600).await;
        self.shot(cx, "preview-next");
        self.act(cx, |win, cx| win.press("escape", cx));
        wait(cx, 250).await;
        self.act(cx, |_, cx| {
            assert!(self.workspace.read(cx).preview.is_none())
        });
        self.shot(cx, "preview-closed");
    }

    async fn linked_folders(&self, cx: &mut AsyncApp, web: &Connection, remote: &Location) {
        let terminal = web.terminal_with_size(Default::default(), 80, 24).unwrap();
        let archive = remote.path.join("archive");
        let archive_unix = archive.to_string_lossy().replace('\\', "/");
        // This fixture shell reports its current directory just as a shell
        // with OSC 7 integration would, including after the confirmed cd.
        let setup = format!(
            r#"cd '{archive_unix}' && PS1='\[\e[1;36m\]dev@\h\[\e[0m\] \w $ ' && PROMPT_COMMAND='printf "\033]7;file://web-01%s\007" "$PWD"' && printf '\033[2J\033[H'"#
        );
        terminal.send(format!("{setup}\r").into_bytes()).unwrap();
        let mut shell = 0;
        self.resize(cx, 1060., 670.).await;
        self.act(cx, |win, cx| {
            self.workspace.update(cx, |w, cx| {
                let live = w.files[&0].session.clone().unwrap();
                let scope = w.files[&0].bookmarks.clone();
                shell = w.install_channels(0, live, scope, Some(terminal), win, cx);
                w.select_tab(shell, win, cx);
            });
        });
        wait(cx, 500).await;
        self.shot(cx, "linked-start");
        self.act(cx, |win, cx| win.click(("term-files", shell), cx));
        wait(cx, 400).await;
        self.shot(cx, "linked-files");
        self.act(cx, |win, cx| {
            let w = self.workspace.read(cx);
            assert_eq!(w.active, 0);
            assert_eq!(w.active_pane(cx).folder().path, archive);
            win.press("backspace", cx);
        });
        wait(cx, 350).await;
        self.shot(cx, "linked-parent");
        self.act(cx, |win, cx| {
            assert_eq!(
                self.workspace.read(cx).active_pane(cx).folder().path,
                remote.path
            );
            win.click(("tab-cd", 0usize), cx);
        });
        wait(cx, 300).await;
        self.shot(cx, "linked-confirm");
        self.act(cx, |win, cx| win.click("ok", cx));
        wait(cx, 500).await;
        self.shot(cx, "linked-terminal");
        self.act(cx, |_, cx| {
            let w = self.workspace.read(cx);
            assert_eq!(w.active, shell);
            let output = w.shell().unwrap().read(cx).guide_output();
            let prompt = output.lines().rfind(|l| !l.trim().is_empty()).unwrap();
            assert!(
                prompt.contains(&format!("{} $", remote.path.display())),
                "{prompt}"
            );
        });
    }
}
