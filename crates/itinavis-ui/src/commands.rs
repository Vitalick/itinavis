use super::*;
use gpui_kit::component::{button::ButtonVariant, switch::Switch};
use itinavis_files::{Kind, child_path};
use std::{
    collections::VecDeque,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Copy)]
pub(super) enum PathAction {
    Open,
    Create,
    Rename,
}

struct PathForm {
    field: Entity<InputState>,
    dialog: Option<gpui_kit::component::dialog::DialogId>,
    folder: Location,
    original: Option<PathBuf>,
    pane: Entity<FilePane>,
    owner: WeakEntity<Workspace>,
    action: PathAction,
    busy: bool,
    error: Option<String>,
}

impl PathForm {
    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        let name = self.field.read(cx).value();
        if matches!(self.action, PathAction::Open) {
            if let Some(path) = directory(&self.folder, &name) {
                self.pane.update(cx, |p, cx| p.go_to(path, cx));
                return true;
            }
            self.error = Some(label("invalid_path"));
            cx.notify();
            return false;
        }
        let Ok(path) = child_path(&self.folder.path, std::ffi::OsStr::new(name.as_str())) else {
            self.error = Some(label("name_invalid"));
            cx.notify();
            return false;
        };
        if self.original.as_ref() == Some(&path) {
            return true;
        }
        self.error = None;
        self.busy = true;
        cx.notify();
        let folder = self.folder.clone();
        let original = self.original.clone();
        let job = cx.background_spawn(async move {
            if let Some(original) = original {
                folder
                    .at(original)
                    .rename(std::ffi::OsStr::new(name.as_str()))
            } else {
                folder.source.create_dir(&path)?;
                Ok(path)
            }
        });
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |form, win, cx| {
                form.busy = false;
                match result {
                    Ok(path) => {
                        let _ = form.owner.update(cx, |w, cx| {
                            w.refresh_panes(&form.folder, Some((&form.pane, &path)), cx);
                        });
                        if let Some(id) = form.dialog {
                            win.close_dialog_by_id(id, cx);
                        }
                    }
                    Err(e) => {
                        form.error = Some(if e.kind() == io::ErrorKind::AlreadyExists {
                            label("name_exists")
                        } else {
                            format!("{} · {e}", label("path_error"))
                        });
                        form.field.update(cx, |field, cx| field.focus(win, cx));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        false
    }
}

impl Render for PathForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key = match self.action {
            PathAction::Open => "open_path",
            PathAction::Create => "folder_name",
            PathAction::Rename => "new_name",
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .when(self.original.is_some(), |d| d.child(label(key)))
            .child(
                Input::new(&self.field)
                    .id("path-entry")
                    .aria_label(label(key))
                    .disabled(self.busy),
            )
            .when(self.busy, |d| d.child(label("working")))
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_color(cx.theme().danger).child(error))
            })
    }
}

pub(super) struct CommandLine {
    input: Entity<InputState>,
    _events: Subscription,
    history: VecDeque<SharedString>,
    browsing: Option<(usize, SharedString)>,
}

impl CommandLine {
    pub(super) fn new(id: PaneId, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let events = cx.subscribe_in(&input, window, move |w, input, event, window, cx| {
            if w.active != id {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => {
                    let text = input.read(cx).value();
                    if w.run_command(&text, cx) {
                        if let Some(line) = w.command_mut() {
                            line.browsing = None;
                            if line.history.front() != Some(&text) {
                                line.history.push_front(text);
                                line.history.truncate(100);
                            }
                        }
                        input.update(cx, |field, cx| field.set_value("", window, cx));
                        window.focus(&w.focus, cx);
                    }
                }
                InputEvent::Change => {
                    if let Some(line) = w.command_mut() {
                        line.browsing = None;
                    }
                }
                _ => {}
            }
        });
        Self {
            input,
            _events: events,
            history: VecDeque::new(),
            browsing: None,
        }
    }

    fn recall(&mut self, older: bool, window: &mut Window, cx: &mut App) {
        let ix = match &self.browsing {
            Some((ix, _)) if older => ix + 1,
            Some((0, _)) => {
                if let Some((_, draft)) = self.browsing.take() {
                    self.input
                        .update(cx, |field, cx| field.set_value(draft, window, cx));
                }
                return;
            }
            Some((ix, _)) => ix - 1,
            None if older => 0,
            None => return,
        };
        let Some(text) = self.history.get(ix) else {
            return;
        };
        self.browsing
            .get_or_insert_with(|| (ix, self.input.read(cx).value()))
            .0 = ix;
        self.input
            .update(cx, |field, cx| field.set_value(text.clone(), window, cx));
    }
}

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
    fn command_mut(&mut self) -> Option<&mut CommandLine> {
        self.files.get_mut(&self.active)?.command.as_mut()
    }

    pub(super) fn focus_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shell) = self.shell() {
            if self.mode == view::WorkMode::Files {
                self.mode = view::WorkMode::Both;
                cx.notify();
            }
            window.focus(&shell.read(cx).focus.clone(), cx);
        } else if self.settings.command
            && let Some(line) = &self.files[&self.active].command
        {
            line.input.update(cx, |field, cx| field.focus(window, cx));
        }
    }

    pub(super) fn command_bar(&self, command: &CommandLine, cx: &Context<Self>) -> AnyElement {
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
                    .capture_key_down(cx.listener(|w, e: &KeyDownEvent, win, cx| {
                        if e.keystroke.modifiers != Modifiers::default() {
                            return;
                        }
                        match e.keystroke.key.as_str() {
                            "escape" => win.focus(&w.focus, cx),
                            "up" | "down" => {
                                if let Some(line) = w.command_mut() {
                                    line.recall(e.keystroke.key == "up", win, cx);
                                }
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    }))
                    .child(
                        Input::new(&command.input)
                            .id("local-command")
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
            Ok(Some(p)) if p.is_preview() => {
                self.show_preview(Some(p), cx);
                return;
            }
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

    pub(super) fn path_dialog(
        &self,
        action: PathAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.files[&self.active].pane.clone();
        let view = pane.read(cx);
        let folder = view.folder().clone();
        let (initial, title, button, original) = match action {
            PathAction::Open => {
                let path = if folder.source.is_remote() {
                    folder.path.to_string_lossy().replace('\\', "/")
                } else {
                    folder.path.display().to_string()
                };
                (path, label("open_path"), "open", None)
            }
            PathAction::Create if view.ready() => {
                (String::new(), label("folder_name"), "create", None)
            }
            PathAction::Rename if view.has_single_selection() => {
                let Some(item) = view.selected_items().pop() else {
                    return;
                };
                let Some(name) = item.path.file_name() else {
                    return;
                };
                let name = name.to_string_lossy().into_owned();
                let title = format!("{} · {name}", label("rename"));
                (name, title, "rename", Some(item.path))
            }
            _ => return,
        };
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx).default_value(initial);
            field.select_all(window, cx);
            field
        });
        let focus = field.clone();
        let owner = cx.weak_entity();
        let form = cx.new(|_| PathForm {
            field,
            dialog: None,
            folder,
            original,
            pane,
            owner,
            action,
            busy: false,
            error: None,
        });
        let content = form.clone();
        let trigger = self.focus.clone();
        let id = window.open_alert_dialog(cx, move |dialog, _, _| {
            let submit = content.clone();
            let cancel = content.clone();
            let trigger = trigger.clone();
            dialog
                .confirm()
                .title(title.clone())
                .button_props(buttons(button))
                .child(content.clone())
                .on_cancel(move |_, _, cx| !cancel.read(cx).busy)
                .on_ok(move |_, win, cx| {
                    let close = submit.update(cx, |form, cx| form.submit(win, cx));
                    if close {
                        let trigger = trigger.clone();
                        win.defer(cx, move |win, cx| win.focus(&trigger, cx));
                    }
                    close
                })
        });
        form.update(cx, |form, _| form.dialog = Some(id));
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
