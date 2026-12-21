//! Enter browses containers. The context menu explicitly asks the OS to open
//! the file. Only a built-in local path can be handed to the OS directly.
use super::*;
use itinavis_files_ui::archive;
use std::{io, path::Path};
use tempfile::TempDir;

#[derive(Default)]
struct Copies {
    // A shell launch may return before the receiving application opens
    // the file. Keep its private directory across tab and window changes.
    dirs: Vec<TempDir>,
    #[cfg(test)]
    opened: Vec<PathBuf>,
}
impl Global for Copies {}

fn local(file: &Location) -> bool {
    (file.source.as_ref() as &dyn std::any::Any).is::<LocalFiles>()
}

fn temporary_path(file: &Location, dir: &Path) -> io::Result<PathBuf> {
    let name = file.path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    itinavis_files::child_path(dir, name)
}

fn copy_to_temp(file: &Location, dir: &Path) -> io::Result<PathBuf> {
    let path = temporary_path(file, dir)?;
    let mut reader = file.source.open(&file.path)?;
    let mut target = std::fs::File::create_new(&path)?;
    io::copy(&mut reader, &mut target)?;
    target.sync_all()?;
    Ok(path)
}

#[cfg(windows)]
fn system_open(path: &Path) -> io::Result<()> {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Hand a single absolute file name or known folder to the shell, without a command line.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as i32))
    }
}

#[cfg(not(windows))]
fn system_open(path: &Path) -> io::Result<()> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/open");
        command.arg(path);
        command
    };
    #[cfg(not(target_os = "macos"))]
    let mut command = {
        use std::os::unix::fs::PermissionsExt;
        let executable = std::fs::metadata(path)?.permissions().mode() & 0o111 != 0;
        if archive::app_image(path) && !executable {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        if executable && !archive::supported(path) {
            let mut command = Command::new(path);
            if let Some(parent) = path.parent() {
                command.current_dir(parent);
            }
            command
        } else {
            let mut command = Command::new("xdg-open");
            command.arg(path);
            command
        }
    };
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// Use the desktop's combined view, including trash on other mounted volumes.
#[cfg(windows)]
fn system_trash() -> io::Result<()> {
    system_open(Path::new("shell:RecycleBinFolder"))
}

#[cfg(not(windows))]
fn system_trash() -> io::Result<()> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let result = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            r#"tell application "Finder" to open trash"#,
            "-e",
            r#"tell application "Finder" to activate"#,
        ])
        .output()?;
    #[cfg(not(target_os = "macos"))]
    let result = Command::new("xdg-open").arg("trash:///").output()?;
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

enum Ready {
    Archive(Location),
    System(PathBuf, Option<TempDir>),
}

fn prepare(file: &Location, external: bool, temp: Option<TempDir>) -> io::Result<Ready> {
    let path = match &temp {
        Some(dir) => copy_to_temp(file, dir.path())?,
        None if local(file) => std::path::absolute(&file.path)?,
        None => return Err(io::ErrorKind::PermissionDenied.into()),
    };
    if !external {
        if archive::supported(&path) || archive::app_image(&path) {
            return archive::open_from(file.clone(), &path, temp).map(Ready::Archive);
        }
        // Only a registered, enabled archive provider with an explicit
        // extension can become an automatic handler.
        if let Some(addon) = itinavis_plugins::registry().addons().iter().find(|a| {
            a.kind == "archive"
                && !a.extensions.is_empty()
                && a.can_launch()
                && a.matches_path(&path)
        }) {
            return itinavis_files::addon::open_archive(addon.clone(), file.clone(), path, temp)
                .map(Ready::Archive);
        }
    }
    Ok(Ready::System(path, temp))
}

impl Workspace {
    pub(super) fn open_trash(&mut self, cx: &mut Context<Self>) {
        // ShellExecute uses the UI thread's COM apartment. Unix launchers
        // can wait for desktop services or a permission prompt.
        #[cfg(windows)]
        let job = async { system_trash() };
        #[cfg(not(windows))]
        let job = cx.background_spawn(async { system_trash() });
        cx.spawn(async move |owner, cx| {
            if let Err(error) = job.await {
                let _ = owner.update(cx, |workspace, cx| {
                    workspace.notice = Some(format!("{} · {error}", label("drives.trash_error")));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn launch_file(
        &mut self,
        file: Location,
        external: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if local(&file) {
            self.prepare_open(file, external, None, win, cx);
            return;
        }
        // Creating an empty private directory gives the confirmation an
        // exact destination. Cancelling drops it without opening the source.
        let mut builder = tempfile::Builder::new();
        builder.prefix("itinavis-open-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let result = builder
            .tempdir()
            .and_then(|dir| Ok((temporary_path(&file, dir.path())?, dir)));
        let (path, dir) = match result {
            Ok(pair) => pair,
            Err(e) => {
                self.notice = Some(format!("{} · {e}", label("status.failed")));
                cx.notify();
                return;
            }
        };
        let dir = std::rc::Rc::new(std::cell::RefCell::new(Some(dir)));
        let member = file.source.archive_file().is_some();
        let title = label(if member {
            "files.open.member"
        } else {
            "files.open.remote"
        });
        let source = if member {
            file.navigation_label()
        } else {
            self.describe(&file, cx)
        };
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let file = file.clone();
            let dir = dir.clone();
            dialog
                .confirm()
                .title(title.clone())
                .child(source.clone())
                .child(label("files.open.temp_copy"))
                .child(path.display().to_string())
                .footer(commands::buttons("common.open"))
                .on_ok(move |_, win, cx| {
                    if let Some(temp) = dir.borrow_mut().take() {
                        let _ = owner.update(cx, |w, cx| {
                            w.prepare_open(file.clone(), external, Some(temp), win, cx)
                        });
                    }
                    true
                })
        });
    }

    fn prepare_open(
        &mut self,
        file: Location,
        external: bool,
        temp: Option<TempDir>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = self.active;
        let origin = self.files[&from].pane.entity_id();
        let start = self.active_pane(cx).folder().clone();
        let name = file
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let status = format!("{} · {name}", label("files.open.progress"));
        self.notice = Some(status.clone());
        cx.notify();
        let job = cx.background_spawn(async move { prepare(&file, external, temp) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |w, _, cx| {
                if w.notice.as_ref() == Some(&status) {
                    w.notice = None;
                }
                cx.notify();
                if w.files
                    .get(&from)
                    .is_none_or(|slot| slot.pane.entity_id() != origin)
                {
                    return;
                }
                let mut keep = |temp: Option<TempDir>| {
                    if let Some(dir) = temp {
                        cx.default_global::<Copies>().dirs.push(dir);
                    }
                };
                match result {
                    Ok(Ready::Archive(folder)) => {
                        w.files[&from]
                            .pane
                            .update(cx, |pane, cx| pane.enter_archive(&start, folder, cx));
                    }
                    Ok(Ready::System(path, temp)) => {
                        if cfg!(test) {
                            keep(temp);
                            #[cfg(test)]
                            cx.default_global::<Copies>().opened.push(path);
                        } else if let Err(e) = system_open(&path) {
                            w.notice = Some(format!("{} · {name} · {e}", label("status.failed")));
                        } else {
                            keep(temp);
                        }
                    }
                    Err(e) => w.notice = Some(format!("{} · {name} · {e}", label("status.failed"))),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Copies, LocalFiles, Location, Path, Workspace, archive, bind_keys, io};
    use gpui_kit::{AppContext, component::WindowExt};
    use gpui_kit::{
        MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, TestAppContext,
        test::TestWindowExt,
    };
    use itinavis_files::{Entry, FileSource, Kind};
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Remote(AtomicUsize);
    impl FileSource for Remote {
        fn is_remote(&self) -> bool {
            true
        }
        fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
            Ok(vec![
                Entry::posix(dir.join("notes.txt"), Kind::File, Some(4)),
                Entry::posix(dir.join("archive.zip"), Kind::File, Some(22)),
            ])
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn io::Read + Send>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            if path.ends_with("archive.zip") {
                let mut empty = [0; 22];
                empty[..4].copy_from_slice(b"PK\x05\x06");
                return Ok(Box::new(io::Cursor::new(empty)));
            }
            Ok(Box::new(io::Cursor::new(b"data")))
        }
    }

    #[gpui_kit::test]
    async fn enter_browses_an_archive_and_open_bypasses_the_mount(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archive.zip");
        let mut empty = [0; 22];
        empty[..4].copy_from_slice(b"PK\x05\x06");
        fs::write(&path, empty).unwrap();
        let root = Location {
            source: Arc::new(LocalFiles),
            path: dir.path().to_owned(),
        };
        let (window, w) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(root, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        let (initial, active) = cx.update(|cx| (w.read(cx).files.len(), w.read(cx).active));
        for key in ["down", "enter"] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.press(key, cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            w.update(cx, |w, cx| {
                let folder = w.active_pane(cx).folder();
                assert_eq!(archive::name(folder), Some("archive.zip"));
                assert_eq!(w.describe(folder, cx), "archive.zip · /");
                assert!(w.tab_hint_text(w.active, cx).contains("ZIP"));
                assert_eq!(w.files.len(), initial);
                assert_eq!(w.active, active);
                assert!(w.active_pane(cx).on_parent());
                assert_eq!(w.display_name(active, cx), "archive.zip");
            });
            win.press("backspace", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            w.update(cx, |w, cx| {
                assert_eq!(w.active_pane(cx).folder().path, dir.path());
                assert_eq!(w.active_pane(cx).selected_file_path(), Some(path.as_path()));
                w.update_pane(cx, |p, cx| {
                    p.set_options(
                        itinavis_files_ui::PaneOptions {
                            system_context_menu: false,
                            right_button_marks: false,
                            ..Default::default()
                        },
                        cx,
                    )
                });
            });
        });
        cx.run_until_parked();
        for action in [
            "menu",
            "down",
            "enter",
            "marking",
            "hold",
            "release",
            "down",
            "enter",
            if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "ctrl-enter"
            },
            "double",
        ] {
            let delay = if action == "release" { 650 } else { 300 };
            cx.background_executor
                .advance_clock(std::time::Duration::from_millis(delay));
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let row = Arc::<Path>::from(path.as_path());
                match action {
                    "menu" => win.right_click(row, cx),
                    "marking" => w.update(cx, |w, cx| {
                        assert_eq!(cx.global::<Copies>().opened, std::slice::from_ref(&path));
                        w.update_pane(cx, |p, cx| {
                            p.set_options(
                                itinavis_files_ui::PaneOptions {
                                    system_context_menu: false,
                                    right_button_marks: true,
                                    ..Default::default()
                                },
                                cx,
                            )
                        });
                    }),
                    "hold" | "release" => {
                        let position = win.find(row).bounds().center();
                        let button = MouseButton::Right;
                        let event = if action == "hold" {
                            PlatformInput::MouseDown(MouseDownEvent {
                                position,
                                button,
                                click_count: 1,
                                ..Default::default()
                            })
                        } else {
                            PlatformInput::MouseUp(MouseUpEvent {
                                position,
                                button,
                                click_count: 1,
                                ..Default::default()
                            })
                        };
                        win.dispatch_event(event, cx);
                    }
                    "double" => win.double_click(row, cx),
                    _ => win.press(action, cx),
                }
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update(|cx| {
            assert_eq!(
                cx.global::<Copies>().opened,
                [path.clone(), path.clone(), path]
            );
            assert_eq!(w.read(cx).files.len(), initial);
            assert_eq!(w.read(cx).active, active);
            assert_eq!(
                archive::tag(w.read(cx).active_pane(cx).folder()),
                Some("ZIP")
            );
        });
    }

    #[gpui_kit::test]
    async fn remote_archive_returns_to_server_root_even_when_both_paths_are_slashes(
        cx: &mut TestAppContext,
    ) {
        let remote = Arc::new(Remote(AtomicUsize::new(0)));
        let root = Location {
            source: remote.clone(),
            path: "/".into(),
        };
        let folder = root.clone();
        let (window, w) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(folder, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        let pane = cx.update(|cx| w.read(cx).files[&w.read(cx).active].pane.clone());
        let file = root.at("/archive.zip".into());
        cx.update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| w.launch_file(file.clone(), false, win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            assert_eq!(remote.0.load(Ordering::Relaxed), 0);
            win.click("ok", cx);
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        pane.update(cx, |p, cx| {
            assert_eq!(archive::name(p.folder()), Some("archive.zip"));
            assert!(p.folder().host_folder().same_location(&root));
            assert_eq!(p.folder().navigation_label(), "/archive.zip");
            p.set_path_locked(true, cx);
            p.parent(cx);
            assert!(p.ready());
            assert!(p.folder().source.archive_file().is_some());
            p.set_path_locked(false, cx);
            p.open(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(w.read(cx).active_pane(cx).folder().same_location(&root));
            assert_eq!(
                pane.read(cx).selected_file_path(),
                Some(file.path.as_path())
            );
            assert_eq!(remote.0.load(Ordering::Relaxed), 1);
        });
    }

    #[gpui_kit::test]
    async fn remote_open_waits_for_permission_and_passes_only_a_private_copy(
        cx: &mut TestAppContext,
    ) {
        let remote = Arc::new(Remote(AtomicUsize::new(0)));
        let file = Location {
            source: remote.clone(),
            path: "/notes.txt".into(),
        };
        let dir = tempfile::tempdir().unwrap();
        let root = Location {
            source: Arc::new(LocalFiles),
            path: dir.path().to_owned(),
        };
        let (window, w) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(root, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        for button in ["cancel", "ok"] {
            cx.update_window(window, |_, win, cx| {
                w.update(cx, |w, cx| w.launch_file(file.clone(), false, win, cx))
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.has_active_dialog(cx));
                assert_eq!(remote.0.load(Ordering::Relaxed), 0);
                win.click(button, cx);
            })
            .unwrap();
            cx.background_executor
                .advance_clock(std::time::Duration::from_millis(300));
            cx.run_until_parked();
        }
        assert_eq!(remote.0.load(Ordering::Relaxed), 1);
        cx.update(|cx| {
            let copies = cx.global::<Copies>();
            assert_eq!(copies.opened, [copies.dirs[0].path().join("notes.txt")]);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let dir = copies.dirs[0].path().metadata().unwrap();
                assert_eq!(dir.permissions().mode() & 0o077, 0);
            }
            assert_eq!(fs::read(&copies.opened[0]).unwrap(), b"data");
        });
    }
}
