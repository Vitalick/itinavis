use super::*;
use gpui_kit::component::{button::ButtonVariant, switch::Switch};
use itinavis_files::{Kind, child_path};
use itinavis_viewer::ViewerPlugin;
use std::{
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn buttons(action: &str) -> DialogButtonProps {
    DialogButtonProps::default()
        .ok_text(label(action))
        .cancel_text(label("cancel"))
}

fn edit(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let mut command = Command::new("notepad.exe");
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg("-e");
        c
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut command = Command::new("xdg-open");
    command.arg(path).spawn().map(|_| ())
}

fn directory(folder: &Location, text: &str) -> Option<PathBuf> {
    let text = text.trim().trim_matches('"');
    if text.is_empty() {
        return None;
    }
    if !folder.source.is_remote() {
        return match text {
            "." => Some(folder.path.clone()),
            ".." => folder.path.parent().map(Path::to_owned),
            _ => Some(folder.path.join(text)),
        };
    }
    let mut path = if text.starts_with('/') {
        PathBuf::from("/")
    } else {
        folder.path.clone()
    };
    for part in text.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                path.pop();
            }
            _ if part.contains('\\') || Path::new(part).file_name() != Some(part.as_ref()) => {
                return None;
            }
            _ => path.push(part),
        }
    }
    Some(path)
}

fn execute(text: &str, cwd: &Path) -> io::Result<String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd.exe");
        c.creation_flags(0x08000000)
            .args(["/d", "/s", "/c"])
            .raw_arg(format!("\"{text}\""));
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", text]);
        c
    };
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

impl Workspace {
    pub(super) fn focus_command(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shell) = self.shell() {
            window.focus(&shell.read(cx).focus.clone(), cx);
        } else if self.settings.command {
            self.command.update(cx, |field, cx| field.focus(window, cx));
        }
    }

    pub(super) fn command_bar(&self, cx: &Context<Self>) -> AnyElement {
        let path = self.active_pane(cx).folder().path.display().to_string();
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .child(
                Button::new("cwd")
                    .small()
                    .ghost()
                    .label(label("command"))
                    .tooltip("Ctrl+↓")
                    .on_click(cx.listener(|w, _, win, cx| w.focus_command(win, cx))),
            )
            .child(
                div()
                    .max_w(relative(0.35))
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{path} >")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .on_key_down(cx.listener(|w, e: &KeyDownEvent, win, cx| {
                        if e.keystroke.key == "escape" {
                            win.focus(&w.focus, cx);
                        }
                    }))
                    .child(
                        Input::new(&self.command)
                            .small()
                            .aria_label(label("command")),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn run_command(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let text = text.trim();
        if text.is_empty() || self.shell().is_some() {
            return false;
        }
        let folder = self.active_pane(cx).folder().clone();
        if let Some((verb, rest)) = text.split_once(' ')
            && verb.eq_ignore_ascii_case("cd")
        {
            let Some(path) = directory(&folder, rest) else {
                return false;
            };
            self.update_pane(cx, |p, cx| p.go_to(path, cx));
        } else {
            let text = text.to_string();
            self.notice = Some(label("running"));
            let job = cx.background_spawn(async move { (execute(&text, &folder.path), folder) });
            cx.spawn(async move |owner, cx| {
                let (result, folder) = job.await;
                let _ = owner.update(cx, |w, cx| {
                    w.notice =
                        Some(result.unwrap_or_else(|e| format!("{} · {e}", label("failed"))));
                    w.refresh_location(&folder, cx);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
        true
    }

    pub(super) fn edit_file(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.active_pane(cx).selected_file()
            && !file.source.is_remote()
            && let Err(e) = edit(&file.path)
        {
            self.notice = Some(format!("{} · {e}", label("failed")));
            cx.notify();
        }
    }

    pub(super) fn view_file(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.active_pane(cx).selected_file() else {
            return;
        };
        let plugin = match ViewerPlugin::for_file(&file.path) {
            Ok(Some(p)) => p,
            Ok(None) => {
                self.toggle_preview(cx);
                return;
            }
            Err(e) => {
                self.notice = Some(format!("{} · {e}", label("plugin_error")));
                cx.notify();
                return;
            }
        };
        let job = cx.background_spawn(async move {
            let input = if file.source.is_remote() {
                Some(file.source.open(&file.path)?)
            } else {
                None
            };
            plugin.open(&file.path, input)
        });
        cx.spawn(async move |owner, cx| {
            if let Err(e) = job.await {
                let _ = owner.update(cx, |w, cx| {
                    w.notice = Some(format!("{} · {e}", label("plugin_error")));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn search_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.files[&self.active].pane.clone();
        let name = cx.new(|cx| InputState::new(window, cx));
        let min = cx.new(|cx| InputState::new(window, cx));
        let focus = name.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (name, min, pane) = (name.clone(), min.clone(), pane.clone());
            dialog
                .confirm()
                .title(label("search"))
                .button_props(buttons("find"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .text_sm()
                        .child(label("name_part"))
                        .child(Input::new(&name).aria_label(label("name_part")))
                        .child(label("min_bytes"))
                        .child(Input::new(&min).aria_label(label("min_bytes")))
                        .child(label("find_next")),
                )
                .on_ok(move |_, _, cx| {
                    let name = name.read(cx).value().to_string();
                    let text = min.read(cx).value().to_string();
                    let min = if text.trim().is_empty() {
                        None
                    } else if let Ok(n) = text.trim().parse() {
                        Some(n)
                    } else {
                        return false;
                    };
                    pane.update(cx, |p, cx| p.find(name, min, cx));
                    true
                })
        });
        window.on_next_frame(move |win, cx| focus.update(cx, |field, cx| field.focus(win, cx)));
    }

    pub(super) fn path_dialog(&self, create: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.active_pane(cx);
        if create && !pane.ready() {
            return;
        }
        let folder = pane.folder().clone();
        let initial = if create {
            String::new()
        } else if folder.source.is_remote() {
            folder.path.to_string_lossy().replace('\\', "/")
        } else {
            folder.path.display().to_string()
        };
        let field = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        let owner = cx.weak_entity();
        let key = if create { "mkdir" } else { "open_path" };
        let focus = field.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (field, owner, folder) = (field.clone(), owner.clone(), folder.clone());
            dialog
                .confirm()
                .title(label(key))
                .button_props(buttons(if create { "create" } else { "open" }))
                .child(Input::new(&field).aria_label(label(key)))
                .on_ok(move |_, _, cx| {
                    let name = field.read(cx).value().to_string();
                    let path = if create {
                        child_path(&folder.path, name.trim().as_ref()).ok()
                    } else {
                        directory(&folder, &name)
                    };
                    let Some(path) = path else {
                        return false;
                    };
                    let _ = owner.update(cx, |w, cx| {
                        if create {
                            w.mutate(folder.clone(), move |f| f.source.create_dir(&path), cx);
                        } else {
                            w.update_pane(cx, |p, cx| p.go_to(path, cx));
                        }
                    });
                    true
                })
        });
        window.on_next_frame(move |win, cx| focus.update(cx, |field, cx| field.focus(win, cx)));
    }

    pub(super) fn confirm_file(&self, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.active_pane(cx);
        let items = pane.selected_items();
        if items.len() != 1 || items[0].kind == Kind::Other {
            return;
        }
        let item = items[0].clone();
        let source = pane.folder().clone();
        let action = if delete { "delete" } else { "move" };
        let props = buttons(action);
        let (detail, props, destination) = if delete {
            (
                label("permanent"),
                props.ok_variant(ButtonVariant::Danger),
                None,
            )
        } else {
            let Some(target) = self.destination(cx).filter(|_| pane.can_move()) else {
                return;
            };
            (self.describe(target, cx), props, Some(target.clone()))
        };
        let owner = cx.weak_entity();
        let name = self.describe(&source.at(item.path.clone()), cx);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, item, source) = (owner.clone(), item.clone(), source.clone());
            let destination = destination.clone();
            dialog
                .confirm()
                .title(format!("{} · {name}", label(action)))
                .description(detail.clone())
                .button_props(props.clone())
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        // Keep both locations from the confirmation, even if a background
                        // refresh or a new connection changes the active panel.
                        if let Some(target) = &destination {
                            w.start_transfer(
                                source.clone(),
                                vec![item.clone()],
                                target.clone(),
                                true,
                                cx,
                            );
                        } else {
                            let item = item.clone();
                            w.mutate(
                                source.clone(),
                                move |f| f.source.remove(&item.path, item.kind),
                                cx,
                            );
                        }
                    });
                    true
                })
        });
    }

    fn mutate(
        &self,
        folder: Location,
        op: impl FnOnce(&Location) -> io::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let job = cx.background_spawn(async move { (op(&folder), folder) });
        cx.spawn(async move |owner, cx| {
            let (result, folder) = job.await;
            let _ = owner.update(cx, |w, cx| {
                if let Err(e) = result {
                    w.notice = Some(format!("{} · {e}", label("failed")));
                }
                w.refresh_location(&folder, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn preferences(&self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let settings = &owner.read(cx).settings;
            let switches = [
                ("dual", settings.dual),
                ("buttons", settings.buttons),
                ("cmdline", settings.command),
                ("compact", settings.options.compact),
                ("dots", settings.options.show_dotfiles),
                ("exact", settings.options.exact_bytes),
                ("serial", settings.serial),
            ]
            .map(|(key, value)| {
                let owner = owner.clone();
                Switch::new(key)
                    .checked(value)
                    .label(label(key))
                    .on_change(move |next, _, cx| {
                        owner.update(cx, |w, cx| {
                            match key {
                                "dual" => w.settings.dual = *next,
                                "buttons" => w.settings.buttons = *next,
                                "cmdline" => w.settings.command = *next,
                                "compact" => w.settings.options.compact = *next,
                                "dots" => w.settings.options.show_dotfiles = *next,
                                "exact" => w.settings.options.exact_bytes = *next,
                                "serial" => {
                                    w.settings.serial = *next;
                                    w.schedule_transfers(cx);
                                }
                                _ => return,
                            }
                            for slot in w.files.values() {
                                slot.pane
                                    .update(cx, |p, cx| p.set_options(w.settings.options, cx));
                            }
                            w.save_settings(cx);
                            cx.notify();
                        })
                    })
            });
            let owner = owner.clone();
            dialog.title(label("settings")).child(
                div().flex().flex_col().gap_3().children(switches).child(
                    Button::new("plugins")
                        .label(label("plugins"))
                        .on_click(move |_, win, cx| {
                            if let Err(e) =
                                itinavis_viewer::ensure_plugin_config().and_then(|path| edit(&path))
                            {
                                owner.update(cx, |w, cx| {
                                    w.notice = Some(format!("{} · {e}", label("plugin_error")));
                                    cx.notify();
                                });
                            }
                            win.close_dialog(cx);
                        }),
                ),
            )
        });
    }
}
