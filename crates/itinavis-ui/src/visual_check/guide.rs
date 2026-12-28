//! Run via testing/docker/Test-Guide.ps1. Each language gets a fresh process,
//! a temporary profile, and two loopback OpenSSH servers with pinned keys.
mod files;
mod highlights;
mod media;

use super::*;
use crate::{menus::Item, remote::Live};
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Entity, Window, component::WindowExt};
use itinavis_files::LocalFiles;
use itinavis_ssh::{Connection, Options};
use std::{env, fs, path::PathBuf};

#[test]
#[ignore = "Use testing/docker/Test-Guide.ps1 on a Windows desktop"]
fn guide_en() {
    capture("en");
}

#[test]
#[ignore = "Use testing/docker/Test-Guide.ps1 on a Windows desktop"]
fn guide_ru() {
    capture("ru");
}

#[test]
#[ignore = "Use testing/docker/Test-Guide.ps1 on a Windows desktop"]
fn guide_zh() {
    capture("zh");
}

fn connect(prefix: &str) -> Connection {
    assert_eq!(env::var("ITINAVIS_TEST_SSH_HOST").unwrap(), "127.0.0.1");
    Connection::open(Options {
        host: "127.0.0.1".into(),
        port: env::var(format!("{prefix}_PORT")).unwrap().parse().unwrap(),
        user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        password: env::var(format!("{prefix}_PASSWORD")).unwrap(),
        agent: None,
        private_key: None,
        trusted_fingerprint: None,
        challenges: None,
    })
    .unwrap()
}

const FILE: &str = "website.zip";
const BYTES: usize = 4 * 1024 * 1024;

fn pinned_command(language: &str) -> &'static str {
    match language {
        "ru" => "Прочитать",
        "zh" => "读取文件",
        _ => "Read file",
    }
}

fn capture(language: &'static str) {
    let dir = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(dir.join("known_hosts").is_file());
    itinavis_config::set_workspace(dir.clone()).unwrap();
    let output = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug/guide")
        .join(language);
    fs::create_dir_all(&output).unwrap();
    let root = dir.join(language);
    fs::create_dir(&root).unwrap();
    // Use a relative local path so the screenshot never includes the Windows user.
    env::set_current_dir(&root).unwrap();
    fs::create_dir_all("Outbox/assets").unwrap();
    fs::create_dir("Outbox/docs").unwrap();
    for file in ["index.html", "logo.svg", "release.md", "styles.css"] {
        fs::write(Path::new("Outbox").join(file), [1; 1420]).unwrap();
    }
    fs::write(Path::new("Outbox").join(FILE), vec![42; BYTES]).unwrap();
    let web = connect("ITINAVIS_GUIDE");
    let build = connect("ITINAVIS_TEST_SSH");
    let remote = web
        .files()
        .unwrap()
        .at(format!("/srv/{language}/releases").into());
    let (send, receive) = mpsc::channel();
    application()
        .with_assets(crate::icons::Icons)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::icons::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            let mut settings = Settings::read();
            settings.language = language;
            settings.configured = true;
            settings.restore_layout = false;
            settings.show_tabs = true;
            settings.tab_bar.hide_single = false;
            settings.command = true;
            settings.buttons = true;
            settings.edit_panes(None, |pane| pane.drive_bar = false);
            settings.transfer.rate_kib = 1024;
            settings.terminal_font_size = 20;
            settings.scheme = itinavis_terminal::Scheme::Theme;
            settings.appearance = Appearance::Dark;
            settings.save().unwrap();
            let path = crate::settings::config_file("terminal-commands.json").unwrap();
            let name = pinned_command(language);
            let command = serde_json::json!({
                (name): {
                    "body": format!("cat /srv/{language}/releases/{{{{value}}}}"),
                    "language": "bash",
                    "prompt": match language { "ru" => "Имя файла", "zh" => "文件名", _ => "File name" }
                }
            });
            crate::settings::write_json(&path, &command).unwrap();
            crate::settings::write_json(&path.with_extension("pinned.json"), &[name]).unwrap();
            let options = WindowOptions {
                show: false,
                focus: false,
                ..Default::default()
            };
            let local = Location {
                source: Arc::new(LocalFiles),
                path: "Outbox".into(),
            };
            let dest = remote.clone();
            let opened = gpui_kit::open_window(options, cx, move |win, cx| {
                let workspace = cx.new(|cx| Workspace::open_workspace(local, true, win, cx));
                workspace.update(cx, |w, cx| {
                    let right = w.split_leaf(0, Axis::Columns);
                    w.add_files(right, dest.clone(), win, cx);
                    let scope = w.files[&right].bookmarks.clone();
                    w.install_channels(
                        right,
                        Live::for_test("Web", dest),
                        scope,
                        None::<itinavis_ssh::Terminal>,
                        win,
                        cx,
                    );
                    w.select_tab(0, win, cx);
                });
                workspace
            });
            cx.spawn(async move |cx| {
                let (window, workspace) = opened.await.unwrap();
                let guide = Guide {
                    window,
                    workspace,
                    output,
                };
                guide.resize(cx, 1160., 590.).await;
                guide.copy(cx, &remote).await;
                guide.highlights(cx, &web, &remote).await;
                guide.command(cx, web, build).await;
                guide.overview(cx, language).await;
                media::save_overview(language);
                send.send(()).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    receive.try_recv().expect("guide capture interrupted");
}

struct Guide {
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    output: PathBuf,
}

async fn wait(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

impl Guide {
    fn act(&self, cx: &mut AsyncApp, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, win, cx| {
            win.render_frame(cx);
            f(win, cx);
            win.render_frame(cx);
        })
        .unwrap();
    }

    async fn resize(&self, cx: &mut AsyncApp, width: f32, height: f32) {
        self.act(cx, |win, _| win.resize(size(px(width), px(height))));
        wait(cx, 350).await;
        for _ in 0..4 {
            self.act(cx, |win, cx| {
                win.set_scale_factor(1.);
                win.simulate_mouse_move(point(px(0.), px(0.)), cx);
            });
            wait(cx, 70).await;
        }
    }

    fn shot(&self, cx: &mut AsyncApp, name: &str) {
        self.act(cx, |win, cx| {
            win.simulate_mouse_move(point(px(0.), px(0.)), cx);
            win.render_frame(cx);
            win.render_frame(cx);
            let image = win.render_to_image().unwrap();
            let (w, h) = image.dimensions();
            let size = win.viewport_size();
            let rect = image::imageops::crop_imm(
                &image,
                0,
                0,
                w.min(f32::from(size.width) as u32),
                h.min(f32::from(size.height) as u32),
            );
            rect.to_image()
                .save(self.output.join(format!("{name}.png")))
                .unwrap();
        });
    }

    async fn copy(&self, cx: &mut AsyncApp, remote: &Location) {
        self.act(cx, |win, cx| {
            self.workspace
                .update(cx, |w, cx| w.perform(Item::About, win, cx))
        });
        wait(cx, 220).await;
        self.shot(cx, "about");
        self.act(cx, |win, cx| {
            assert!(win.find("about-repository").visible());
            assert!(win.find("check-updates").visible());
            win.close_dialog(cx);
        });
        wait(cx, 180).await;
        self.shot(cx, "folders");
        self.act(cx, |win, cx| {
            win.click(Arc::<Path>::from(Path::new("Outbox").join(FILE)), cx);
            win.press("insert", cx);
        });
        self.shot(cx, "select");
        self.act(cx, |win, cx| win.press("f5", cx));
        wait(cx, 200).await;
        self.shot(cx, "review");
        self.act(cx, |win, cx| {
            assert_eq!(win.find("tx-path").value(), remote.path.to_str());
            win.press("enter", cx);
        });
        wait(cx, 300).await;
        self.act(cx, |win, cx| {
            win.clear_notifications(cx);
            win.click("operations", cx);
        });
        for n in 0..7 {
            wait(cx, 430).await;
            self.shot(cx, &format!("copy-{n}"));
        }
        let path = remote.source.child(&remote.path, FILE.as_ref()).unwrap();
        for _ in 0..120 {
            wait(cx, 100).await;
            if remote
                .source
                .list(&remote.path)
                .unwrap()
                .iter()
                .any(|e| e.path == path && e.size == Some(BYTES as u64))
            {
                break;
            }
        }
        let mut bytes = Vec::new();
        remote
            .source
            .open(&path)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes.len(), BYTES);
        assert!(bytes.iter().all(|&b| b == 42));
        self.act(cx, |win, cx| win.click("hide-ops", cx));
        wait(cx, 300).await;
        self.shot(cx, "copied");
    }

    async fn command(&self, cx: &mut AsyncApp, web: Connection, build: Connection) {
        let sessions = [("Web", web), ("Build", build)].map(|(name, ssh)| {
            let terminal = ssh.terminal_with_size(Default::default(), 80, 24).unwrap();
            terminal
                .send(
                    b"PS1='\\[\\e[1;36m\\]dev@\\h\\[\\e[0m\\] ~ $ '; printf '\\033[2J\\033[H'\r"
                        .to_vec(),
                )
                .unwrap();
            (name, terminal)
        });
        let mut tabs = Vec::new();
        self.act(cx, |win, cx| {
            win.clear_notifications(cx);
            self.workspace.update(cx, |w, cx| {
                for (id, (name, terminal)) in sessions.into_iter().enumerate() {
                    let folder = crate::remote::channels::terminal_location();
                    w.create_tab(id, Some(folder.clone()), win, cx);
                    let tab = w.active;
                    let scope = w.files[&tab].bookmarks.clone();
                    let mut live = Live::for_test(name, folder);
                    Arc::get_mut(&mut live).unwrap().files.take();
                    w.install_channels(tab, live, scope, Some(terminal), win, cx);
                    tabs.push(tab);
                }
                w.select_tab(tabs[0], win, cx);
            });
        });
        self.resize(cx, 1024., 520.).await;
        wait(cx, 200).await;
        self.shot(cx, "terminals");
        self.act(cx, |win, cx| {
            win.click("command-targets", cx);
            win.render_frame(cx);
            win.click("visible", cx);
            win.click("send-enter", cx);
            win.click("send-simultaneous", cx);
            for &id in &tabs {
                assert_eq!(win.find(("destination", id)).checked(), Some(true));
                assert!(win.find(("recipient-underline", id)).visible());
            }
        });
        self.shot(cx, "recipients");
        self.act(cx, |win, cx| {
            win.press("escape", cx);
            win.click("terminal-command", cx);
            win.input("hostname", cx);
        });
        self.shot(cx, "draft");
        self.act(cx, |win, cx| win.press("enter", cx));
        wait(cx, 650).await;
        self.shot(cx, "hostname");
        self.act(cx, |win, cx| {
            for (&id, name) in tabs.iter().zip(["web-01", "build-02"]) {
                let shell = self.workspace.read(cx).files[&id].shell.as_ref().unwrap();
                assert!(
                    shell
                        .read(cx)
                        .guide_output()
                        .lines()
                        .any(|line| line.trim() == name)
                );
            }
            win.click("direct", cx);
        });
        self.shot(cx, "direct");
        self.act(cx, |win, cx| win.click("command-live", cx));
        for key in ["p", "w", "d"] {
            self.act(cx, |win, cx| win.press(key, cx));
            wait(cx, 240).await;
            self.shot(cx, &format!("direct-{key}"));
        }
        self.act(cx, |_, cx| {
            for id in &tabs {
                let shell = self.workspace.read(cx).files[id].shell.as_ref().unwrap();
                assert!(shell.read(cx).guide_output().trim_end().ends_with("pwd"));
            }
        });
        self.act(cx, |win, cx| win.click(("tab", tabs[1]), cx));
        self.shot(cx, "paused");
        self.act(cx, |win, cx| {
            win.click("command-live", cx);
            for _ in 0..3 {
                win.press("backspace", cx);
            }
            win.press("escape", cx);
            win.click("command-targets", cx);
            win.click("active", cx);
            assert_eq!(win.find(("destination", tabs[0])).checked(), Some(false));
            assert_eq!(win.find(("destination", tabs[1])).checked(), Some(true));
        });
        self.shot(cx, "active");
    }

    async fn overview(&self, cx: &mut AsyncApp, language: &str) {
        self.act(cx, |win, cx| {
            win.press("escape", cx);
            win.click(("tab", 1usize), cx);
            let web = self.workspace.read(cx).groups[&0].tabs[1];
            win.click(("tab", web), cx);
        });
        self.resize(cx, 1160., 560.).await;
        self.shot(cx, "parameter-start");
        self.act(cx, |win, cx| {
            win.click(format!("pinned-command-{}", pinned_command(language)), cx);
        });
        wait(cx, 220).await;
        self.shot(cx, "parameter-prompt");
        self.act(cx, |win, cx| {
            win.click("snippet.value", cx);
            win.input("status.txt", cx);
        });
        self.shot(cx, "parameter-filled");
        self.act(cx, |win, cx| win.click("ok", cx));
        wait(cx, 600).await;
        self.shot(cx, "parameter-result");
        self.act(cx, |win, cx| {
            let w = self.workspace.read(cx);
            assert!(
                w.shell()
                    .unwrap()
                    .read(cx)
                    .guide_output()
                    .contains("Build 1042")
            );
            win.click(("tab", 1usize), cx);
            win.clear_notifications(cx);
        });
        // Keep the viewport, active tab and file selection identical in both renders.
        for (theme, name) in [
            (Appearance::Dark, "overview-dark"),
            (Appearance::Light, "overview-light"),
        ] {
            self.act(cx, |win, cx| {
                self.workspace
                    .update(cx, |w, _| w.settings.appearance = theme);
                theme.apply(win, cx);
            });
            wait(cx, 240).await;
            self.shot(cx, name);
        }
    }
}
