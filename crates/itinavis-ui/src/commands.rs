use super::*;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
#[cfg(test)]
mod tests;
use std::{
    collections::VecDeque,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Copy)]
pub(super) enum PathAction {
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
        let Ok(path) = self
            .folder
            .source
            .child(&self.folder.path, std::ffi::OsStr::new(name.as_str()))
        else {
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
    _folder_events: Subscription,
    folder: PathBuf,
    drafts: VecDeque<(PathBuf, SharedString)>,
    history: VecDeque<SharedString>,
    browsing: Option<(usize, SharedString)>,
}

impl CommandLine {
    pub(crate) fn rebind(
        self,
        id: PaneId,
        pane: &Entity<FilePane>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let mut current = Self::new(id, pane, window, cx);
        let text = self.input.read(cx).value();
        current
            .input
            .update(cx, |field, cx| field.set_value(text, window, cx));
        current.drafts = self.drafts;
        current.history = self.history;
        current.browsing = self.browsing;
        current
    }

    pub(super) fn new(
        id: PaneId,
        pane: &Entity<FilePane>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let folder_events = cx.subscribe_in(pane, window, move |w, pane, event, window, cx| {
            if matches!(event, PaneEvent::Selection)
                && let Some(line) = w.files.get_mut(&id).and_then(|slot| slot.command.as_mut())
            {
                let folder = &pane.read(cx).folder().path;
                if *folder != line.folder {
                    line.change_folder(folder.clone(), window, cx);
                }
            }
        });
        let events = cx.subscribe_in(&input, window, move |w, input, event, window, cx| {
            if !w.command_available(id, cx)
                || w.groups[&w.group(id)].active != id
                || w.files[&id]
                    .command
                    .as_ref()
                    .is_none_or(|line| line.input.entity_id() != input.entity_id())
            {
                return;
            }
            match event {
                InputEvent::Focus => w.activate(id, cx),
                InputEvent::PressEnter { .. }
                    if w.active == id && input.focus_handle(cx).is_focused(window) =>
                {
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
                InputEvent::Change if w.active == id => {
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
            _folder_events: folder_events,
            folder: pane.read(cx).folder().path.clone(),
            drafts: VecDeque::new(),
            history: VecDeque::new(),
            browsing: None,
        }
    }

    fn change_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut App) {
        // Browsing history must not replace the unfinished command for the old folder.
        let draft = self
            .browsing
            .take()
            .map_or_else(|| self.input.read(cx).value(), |(_, draft)| draft);
        let previous = std::mem::replace(&mut self.folder, folder);
        let restored = self
            .drafts
            .iter()
            .position(|(path, _)| path == &self.folder)
            .and_then(|i| self.drafts.remove(i))
            .map(|(_, text)| text)
            .unwrap_or_default();
        if !draft.is_empty() {
            self.drafts.push_front((previous, draft));
            self.drafts.truncate(100);
        }
        self.input
            .update(cx, |field, cx| field.set_value(restored, window, cx));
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
        self.recall_index(ix, window, cx);
    }

    fn recall_index(&mut self, ix: usize, window: &mut Window, cx: &mut App) {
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

pub(super) fn edit(path: &Path) -> io::Result<()> {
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

pub(super) use itinavis_files_ui::directory;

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

    // Virtual locations and connection screens keep a backing pane whose
    // last directory must never become an implicit command target.
    fn local_command(&self, id: PaneId, cx: &App) -> Option<&CommandLine> {
        let slot = self.files.get(&id)?;
        let line = slot.command.as_ref()?;
        let pane = slot.pane.read(cx);
        (!self.expanded
            && slot.attempt.is_none()
            && slot.resume.is_none()
            && !slot.terminal_tab
            && slot.shell.is_none()
            && !pane.is_computer()
            && !pane.folder().source.is_remote())
        .then_some(line)
    }

    pub(super) fn command_available(&self, id: PaneId, cx: &App) -> bool {
        self.settings.command && self.local_command(id, cx).is_some()
    }

    pub(super) fn can_focus_command(&self, cx: &App) -> bool {
        let slot = &self.files[&self.active];
        self.command_available(self.active, cx)
            || (slot.attempt.is_none()
                && slot.resume.is_none()
                && (slot.shell.is_some()
                    || slot.session.as_ref().is_some_and(|s| s.has_terminal())))
    }

    pub(super) fn focus_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_focus_command(cx) {
            return;
        }
        if self.command_available(self.active, cx) {
            if self.sending_commands(cx) {
                return;
            }
            if self.command_dispatch.take().is_some() {
                cx.notify();
            }
            let Some(line) = self.local_command(self.active, cx) else {
                return;
            };
            line.input.update(cx, |field, cx| field.focus(window, cx));
        } else if let Some(shell) = self.shell() {
            window.focus(&shell.read(cx).focus.clone(), cx);
        } else {
            self.linked_terminal(self.active, window, cx);
        }
    }

    fn command_menu(&self, id: PaneId, mut menu: PopupMenu, cx: &Context<Self>) -> PopupMenu {
        let Some(line) = self.local_command(id, cx) else {
            return menu;
        };
        let path = line.folder.display().to_string();
        let owner = cx.weak_entity();
        menu = menu
            .scrollable(true)
            .item(
                PopupMenuItem::new(label("prop_copy_path")).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                }),
            )
            .item(
                PopupMenuItem::new(label("command_history_clear"))
                    .disabled(line.history.is_empty())
                    .on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            if !w.command_available(id, cx) {
                                return;
                            }
                            w.activate(id, cx);
                            if let Some(line) = w.command_mut() {
                                if let Some((_, draft)) = line.browsing.take() {
                                    line.input
                                        .update(cx, |field, cx| field.set_value(draft, win, cx));
                                }
                                line.history.clear();
                            }
                            w.focus_command(win, cx);
                        });
                    }),
            );
        if line.history.is_empty() {
            return menu;
        }
        menu = menu.separator();
        for (ix, text) in line.history.iter().enumerate() {
            let owner = cx.weak_entity();
            let text = text.clone();
            let mut shown: String = text
                .chars()
                .take(56)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            if text.len() > shown.len() {
                shown.push('…');
            }
            let caption = shown.clone();
            menu = menu.item(
                PopupMenuItem::element(move |_, _| {
                    div()
                        .id(("command-recall", ix))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(caption.clone())
                })
                .accessibility_label(shown)
                .on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        if !w.command_available(id, cx) || w.groups[&w.group(id)].active != id {
                            return;
                        }
                        w.activate(id, cx);
                        if let Some(line) = w.command_mut()
                            && line.history.get(ix) == Some(&text)
                        {
                            // Only populate the input. Execution still requires a separate Enter.
                            line.recall_index(ix, win, cx);
                            w.focus_command(win, cx);
                        }
                    });
                }),
            );
        }
        menu
    }

    pub(super) fn bottom_command_bar(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(dispatch) = self.terminal_command_bar(win, cx) {
            return Some(dispatch);
        }
        let id = self.active;
        if !self.settings.command {
            return None;
        }
        let line = self.local_command(id, cx)?;
        Some(self.command_bar(id, line, cx))
    }

    fn command_bar(&self, id: PaneId, command: &CommandLine, cx: &Context<Self>) -> AnyElement {
        let context = cx.weak_entity();
        let history = context.clone();
        let linked = self.can_cd_here(id, cx);
        let terminal = label(if linked {
            "tab_terminal"
        } else {
            "terminal_here"
        });
        let path = self.files[&id]
            .pane
            .read(cx)
            .folder()
            .path
            .display()
            .to_string();
        div()
            .id(("command-bar", id))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, _, cx| w.activate(id, cx)),
            )
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .when(self.has_command_targets(cx), |bar| {
                bar.child(
                    Button::new("command-targets")
                        .small()
                        .ghost()
                        .icon(assets::IconName::Users)
                        .accessibility_label(label("terminal_recipients"))
                        .tooltip(format!(
                            "{}  {}",
                            label("terminal_dispatch"),
                            itinavis::shortcut("Ctrl+Shift+M")
                        ))
                        .on_click(cx.listener(|w, _, win, cx| w.send_dialog(win, cx))),
                )
            })
            .child(
                Button::new(("local-terminal", id))
                    .small()
                    .ghost()
                    .icon(assets::IconName::SquareTerminal)
                    .accessibility_label(terminal.clone())
                    .tooltip(terminal)
                    .on_click(cx.listener(move |w, _, win, cx| w.linked_terminal(id, win, cx))),
            )
            .when(linked, |bar| bar.child(self.cd_here_button(id, cx)))
            .child(
                Button::new(("terminal-options", id))
                    .small()
                    .ghost()
                    .icon(IconName::ChevronDown)
                    .accessibility_label(label("local_options"))
                    .tooltip(format!(
                        "{}  {}",
                        label("local_options"),
                        itinavis::shortcut("Ctrl+Alt+P")
                    ))
                    .on_click(
                        cx.listener(move |w, _, win, cx| w.local_terminal_dialog(id, win, cx)),
                    ),
            )
            .child(
                div()
                    .id(("cwd", id))
                    .test_support()
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, _, win, cx| {
                            win.prevent_default();
                            if w.command_available(id, cx) {
                                w.activate(id, cx);
                                w.focus_command(win, cx);
                            }
                            cx.stop_propagation();
                        }),
                    )
                    .max_w(relative(0.35))
                    .text_ellipsis_middle()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{path} >"))
                    .context_menu(move |menu, _, cx| {
                        let Some(owner) = context.upgrade() else {
                            return menu;
                        };
                        owner.update(cx, |w, cx| w.command_menu(id, menu, cx))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .capture_key_down(cx.listener(move |w, e: &KeyDownEvent, win, cx| {
                        if w.active != id || !w.command_available(id, cx) {
                            return;
                        }
                        let mods = e.keystroke.modifiers;
                        if e.keystroke.key == "m"
                            && mods.shift
                            && !mods.alt
                            && (mods.control || mods.secondary(cx))
                        {
                            w.send_dialog(win, cx);
                            win.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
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
                            .id(("local-command", id))
                            .small()
                            .aria_label(label("command")),
                    ),
            )
            .child(
                Button::new(("command-history", id))
                    .small()
                    .ghost()
                    .icon(assets::IconName::Clock)
                    .accessibility_label(label("command_history"))
                    .tooltip(label("command_history"))
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(owner) = history.upgrade() else {
                            return menu;
                        };
                        owner.update(cx, |w, cx| w.command_menu(id, menu, cx))
                    }),
            )
            .into_any_element()
    }

    pub(super) fn run_command(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let text = text.trim();
        if text.is_empty() || !self.active_pane(cx).ready() {
            return false;
        }
        let folder = self.active_pane(cx).folder().clone();
        // A navigation may have completed before its selection event reached the input.
        if self
            .local_command(self.active, cx)
            .is_none_or(|line| line.folder != folder.path)
        {
            return false;
        }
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
        if self.active_pane(cx).on_folder() {
            self.toggle_preview(cx);
            return;
        }
        let Some(file) = self.active_pane(cx).selected_file() else {
            return;
        };
        if !self.settings.viewers.external {
            self.toggle_preview(cx);
            return;
        }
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
                        .child(
                            Input::new(&name)
                                .cleanable(true)
                                .aria_label(label("name_part")),
                        )
                        .child(label("min_bytes"))
                        .child(
                            Input::new(&min)
                                .cleanable(true)
                                .aria_label(label("min_bytes")),
                        )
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
            PathAction::Create if view.can_create() => {
                (String::new(), label("folder_name"), "create", None)
            }
            PathAction::Rename if view.writable() && view.has_single_selection() => {
                let Some(item) = view.selected_items().pop() else {
                    return;
                };
                let Ok(name) = folder.source.transfer_name(&item.path) else {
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
        // A popup menu's focus handle disappears before the dialog closes.
        window.focus(&trigger, cx);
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
                .on_ok(move |_, win, cx| submit.update(cx, |form, cx| form.submit(win, cx)))
                .on_close(move |_, win, cx| {
                    let trigger = trigger.clone();
                    win.defer(cx, move |win, cx| win.focus(&trigger, cx));
                })
        });
        form.update(cx, |form, _| form.dialog = Some(id));
        window.on_next_frame(move |win, cx| focus.update(cx, |field, cx| field.focus(win, cx)));
    }
}

#[cfg(test)]
mod command_target_tests {
    use crate::Workspace;
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
    use itinavis_files::{LocalFiles, Location};
    use std::sync::Arc;

    #[gpui_kit::test]
    async fn computer_view_cannot_run_commands_in_previous_folder(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: dir.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.update_window(window, |_, win, _| win.activate_window())
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.settings.command = true;
                assert!(w.can_focus_command(cx));
                w.update_pane(cx, |p, cx| p.show_computer(cx));
                assert!(!w.can_focus_command(cx));
                assert!(!w.run_command("cd ..", cx));
                win.focus(&w.focus, cx);
                w.focus_command(win, cx);
                assert!(w.focus.is_focused(win));
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find(("local-command", 0usize)).is_none());
            assert!(workspace.read(cx).active_pane(cx).is_computer());
        })
        .unwrap();
    }
}
