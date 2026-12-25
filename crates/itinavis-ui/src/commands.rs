use super::*;
use gpui_kit::component::input::{MoveDown, MoveUp, Textarea, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use itinavis_ui_components::DropdownMenu;

/// Keep the same footer in views that have no active execution target.
pub(crate) fn without_target(page: impl IntoElement, cx: &App) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(div().flex_1().min_h_0().child(page))
        .child(footer(
            command_strip(
                div().truncate().child(label("command.title")),
                inactive_field("command.select_terminal", cx),
                div(),
            )
            .text_color(cx.theme().muted_foreground),
            cx,
        ))
        .into_any_element()
}

fn inactive_field(message: &str, cx: &App) -> Div {
    div()
        .h(px(26.))
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border)
        .flex()
        .items_center()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .px_2()
        .child(div().min_w_0().truncate().child(label(message)))
}

pub(crate) fn footer(bar: impl IntoElement, cx: &App) -> AnyElement {
    div()
        .id("command-footer")
        .test_support()
        .border_t_1()
        .border_color(cx.theme().border)
        .flex_shrink_0()
        .child(bar)
        .into_any_element()
}

pub(crate) fn opening() -> Animation {
    Animation::new(std::time::Duration::from_millis(115)).with_easing(|t| 1. - (1. - t).powi(3))
}

pub(crate) fn draft_state(win: &mut Window, cx: &mut Context<TextareaState>) -> TextareaState {
    TextareaState::new(win, cx)
        .auto_grow(1, 5)
        .context_menu(false)
}

pub(crate) fn newline_button(input: &Entity<TextareaState>) -> Button {
    let input = input.clone();
    let hint = format!(
        "{} · {}",
        label("command.newline"),
        itinavis::shortcut("Shift+Enter")
    );
    Button::new("command-newline")
        .small()
        .compact()
        .ghost()
        .icon(assets::IconName::CornerDownLeft)
        .accessibility_label(hint.clone())
        .tooltip(hint)
        .on_click(move |_, win, cx| {
            input.update(cx, |field, cx| {
                if !field.is_composing() {
                    field.replace("\n", win, cx);
                }
                field.focus(win, cx);
            })
        })
}

/// One baseline and the same three slots across local folders and terminals.
pub(crate) fn command_strip(
    title: impl IntoElement,
    editor: impl IntoElement,
    actions: impl IntoElement,
) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .min_h(rems(2.5))
        .py_1()
        .flex_shrink_0()
        .min_w_0()
        .px_3()
        .gap_2()
        .text_sm()
        .child(
            div()
                .w(relative(0.23))
                .min_w_0()
                .max_w(rems(17.5))
                .overflow_hidden()
                .child(title),
        )
        .child(
            div()
                .id("command-input-slot")
                .test_support()
                .flex_1()
                .min_w_0()
                .child(editor),
        )
        .child(
            div()
                .w(rems(12.))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .items_center()
                .gap_1()
                .child(actions),
        )
}
#[cfg(test)]
mod tests;
use std::{
    collections::VecDeque,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

struct PathForm {
    field: Entity<InputState>,
    dialog: Option<gpui_kit::component::dialog::DialogId>,
    folder: Location,
    pane: Entity<FilePane>,
    owner: WeakEntity<Workspace>,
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
            self.error = Some(label("files.name_invalid"));
            cx.notify();
            return false;
        };
        self.error = None;
        self.busy = true;
        cx.notify();
        let folder = self.folder.clone();
        let job = cx.background_spawn(async move {
            folder.source.create_dir(&path)?;
            Ok::<_, io::Error>(path)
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
                            label("files.name_exists")
                        } else {
                            format!("{} · {e}", label("files.path_error"))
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
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                Input::new(&self.field)
                    .id("path-entry")
                    .aria_label(label("files.folders.name"))
                    .disabled(self.busy),
            )
            .when(self.busy, |d| d.child(label("status.working")))
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_color(cx.theme().danger).child(error))
            })
    }
}

pub(super) struct CommandLine {
    input: Entity<TextareaState>,
    pub(crate) opening_ssh: bool,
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
        let remote = pane.read(cx).folder().host_entry().source.is_remote();
        let input = cx.new(|cx| {
            let input = draft_state(window, cx).submit_on_enter(true);
            if remote {
                input.placeholder(label("command.ssh_draft"))
            } else {
                input
            }
        });
        let folder_events = cx.subscribe_in(pane, window, move |w, pane, event, window, cx| {
            if matches!(event, PaneEvent::Selection)
                && let Some(line) = w.files.get_mut(&id).and_then(|slot| slot.command.as_mut())
            {
                let folder = pane.read(cx).folder();
                if folder.source.archive_file().is_none() && folder.path != line.folder {
                    line.change_folder(folder.path.clone(), window, cx);
                }
            }
        });
        let events = cx.subscribe_in(&input, window, move |w, input, event, window, cx| {
            if w.file_command(id, cx).is_none()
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
                InputEvent::PressEnter { shift: false, .. }
                    if w.active == id && input.focus_handle(cx).is_focused(window) =>
                {
                    let text = input.read(cx).value();
                    if w.active_pane(cx).folder().source.is_remote() {
                        w.prepare_ssh_line(id, text, window, cx);
                        return;
                    }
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
            opening_ssh: false,
            _events: events,
            _folder_events: folder_events,
            folder: pane.read(cx).folder().host_folder().path,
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

pub(super) fn buttons(action: &str) -> itinavis_ui_components::DialogButtons {
    itinavis_ui_components::DialogButtons::new(label(action), label("common.cancel"))
}

pub(super) fn dont_ask_again(choice: &Entity<bool>, cx: &App) -> controls::Checkbox {
    let choice = choice.clone();
    controls::Checkbox::new("dont-ask-again")
        .label(label("settings.tabs.dont_ask_again"))
        .checked(*choice.read(cx))
        .on_change(move |checked, win, cx| {
            choice.update(cx, |value, _| *value = *checked);
            win.refresh();
        })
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
    // cmd /c stops at the first newline. Run one UTF-8 batch for a block
    // so directory and environment changes carry over to subsequent lines.
    #[cfg(windows)]
    let script = if text.contains(['\r', '\n']) {
        use std::io::Write as _;
        let mut file = tempfile::Builder::new().suffix(".cmd").tempfile()?;
        file.write_all(b"@echo off\r\nchcp 65001 >nul\r\n")?;
        for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
            write!(file, "{line}\r\n")?;
        }
        Some(file.into_temp_path())
    } else {
        None
    };
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd.exe");
        c.creation_flags(0x08000000).args(["/d", "/s", "/c"]);
        if let Some(script) = &script {
            c.raw_arg(format!("\"\"{}\"\"", script.display()));
        } else {
            c.raw_arg(format!("\"{text}\""));
        }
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

    pub(crate) fn file_draft(&self, cx: &App) -> Option<&Entity<TextareaState>> {
        let line = self.file_command(self.active, cx)?;
        (!line.opening_ssh).then_some(&line.input)
    }

    // Kit identifies the input inside a Textarea by its state entity.
    #[cfg(test)]
    pub(crate) fn command_input_id(&self, id: PaneId) -> gpui_kit::ElementId {
        (
            "input",
            self.files[&id].command.as_ref().unwrap().input.entity_id(),
        )
            .into()
    }

    // A backing folder for a virtual view must never become a command target.
    fn file_command(&self, id: PaneId, cx: &App) -> Option<&CommandLine> {
        let slot = self.files.get(&id)?;
        let line = slot.command.as_ref()?;
        let pane = slot.pane.read(cx);
        (self.settings.command
            && !self.expanded
            && slot.attempt.is_none()
            && slot.resume.is_none()
            && !slot.terminal_tab
            && slot.shell.is_none()
            && !pane.is_computer()
            && !pane.is_activity()
            && pane.folder().source.archive_file().is_none()
            && if pane.folder().source.is_remote() {
                slot.session
                    .as_ref()
                    .is_some_and(|s| s.has_terminal() && !s.disconnected())
            } else {
                slot.session.is_none()
            })
        .then_some(line)
    }

    // Ctrl+Down remains the shortcut for returning from SFTP to SSH.
    // Only the local variant of this action focuses the footer editor.
    pub(super) fn command_available(&self, id: PaneId, cx: &App) -> bool {
        self.file_command(id, cx).is_some() && self.files[&id].session.is_none()
    }

    pub(crate) fn ssh_line_matches(&self, id: PaneId, text: &str, cx: &App) -> bool {
        self.active == id
            && self.file_command(id, cx).is_some_and(|line| {
                let pane = self.files[&id].pane.read(cx);
                pane.ready()
                    && pane.folder().source.is_remote()
                    && line.folder == pane.folder().path
                    && line.input.read(cx).value().as_str() == text
            })
    }

    pub(crate) fn finish_ssh_line(
        &mut self,
        id: PaneId,
        text: SharedString,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.terminal_target(self.active, cx) != Some(id)
            || !self.stage_terminal_draft(&text, win, cx)
        {
            self.notice = Some(label("command.ssh_occupied"));
            cx.notify();
            return;
        }
        if let Some(line) = self.files.get_mut(&id).and_then(|s| s.command.as_mut())
            && line.input.read(cx).value() == text
        {
            line.browsing = None;
            if line.history.front() != Some(&text) {
                line.history.push_front(text);
                line.history.truncate(100);
            }
            line.input
                .update(cx, |field, cx| field.set_value("", win, cx));
        }
    }

    pub(super) fn can_focus_command(&self, cx: &App) -> bool {
        if !self.settings.command {
            return false;
        }
        let slot = &self.files[&self.active];
        self.command_available(self.active, cx)
            || (slot.attempt.is_none()
                && slot.resume.is_none()
                && (slot.shell.is_some()
                    || slot
                        .session
                        .as_ref()
                        .is_some_and(|s| s.has_terminal() && !s.disconnected())))
    }

    pub(super) fn focus_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_focus_command(cx) {
            return;
        }
        if self.command_available(self.active, cx) {
            self.focus_file_line(window, cx);
        } else if let Some(shell) = self.shell() {
            window.focus(&shell.read(cx).focus.clone(), cx);
        } else {
            self.linked_terminal(self.active, window, cx);
        }
    }

    fn focus_file_line(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.sending_commands(cx) {
            return;
        }
        if self.command_dispatch.take().is_some() {
            cx.notify();
        }
        if let Some(line) = self.file_command(self.active, cx) {
            line.input.update(cx, |field, cx| field.focus(win, cx));
        }
    }

    fn command_path(&self, id: PaneId, cx: &App) -> String {
        let slot = &self.files[&id];
        let pane = slot.pane.read(cx);
        let path = pane.folder().source.display_path(pane.displayed_path());
        // Windows inserts backslashes when joining an SFTP child. Preserve
        // native separators for local paths and literal backslashes on Unix.
        #[cfg(windows)]
        if slot.session.as_ref().is_some_and(|s| s.has_ssh_transport()) {
            return path.replace('\\', "/");
        }
        path
    }

    fn command_menu(&self, id: PaneId, mut menu: PopupMenu, cx: &Context<Self>) -> PopupMenu {
        let Some(line) = self.file_command(id, cx) else {
            return menu;
        };
        let path = self.command_path(id, cx);
        let owner = cx.weak_entity();
        menu = menu
            .scrollable(true)
            .item(
                PopupMenuItem::element(move |_, _| {
                    div()
                        .id(("command-copy-path", id))
                        .test_support()
                        .flex_1()
                        .child(label("properties.copy_path"))
                })
                .accessibility_label(label("properties.copy_path"))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                }),
            )
            .item(
                PopupMenuItem::new(label("command.history_clear"))
                    .disabled(line.history.is_empty())
                    .on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            if w.file_command(id, cx).is_none() {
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
                            w.focus_file_line(win, cx);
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
                        if w.file_command(id, cx).is_none() || w.groups[&w.group(id)].active != id {
                            return;
                        }
                        w.activate(id, cx);
                        if let Some(line) = w.command_mut()
                            && line.history.get(ix) == Some(&text)
                        {
                            // Only populate the input. Execution still requires a separate Enter.
                            line.recall_index(ix, win, cx);
                            w.focus_file_line(win, cx);
                        }
                    });
                }),
            );
        }
        menu
    }

    // The live text area belongs to the source window. Giving the same
    // editor two layout widths makes both windows keep invalidating each other.
    pub(crate) fn preview_command_bar(&self, id: PaneId, cx: &Context<Self>) -> AnyElement {
        use gpui_kit::component::Icon;
        let field = |text: SharedString| {
            div()
                .flex_1()
                .min_w_0()
                .h_7()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .px_2()
                .text_sm()
                .line_height(rems(1.625))
                .truncate()
                .child(text)
        };
        if let Some(line) = self.file_command(id, cx) {
            let input = field(line.input.read(cx).value());
            return footer(self.command_bar(id, line, input, cx), cx);
        }
        let Some(draft) = self.preview_terminal_draft(id, cx) else {
            return footer(
                command_strip(
                    div().truncate().child(label("command.title")),
                    inactive_field("command.select_terminal", cx),
                    div(),
                ),
                cx,
            );
        };
        let title = format!(
            "{} · {}",
            label("command.dispatch.recipients"),
            self.display_name(id, cx)
        );
        let input = div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().text_xs().child(label("command.dispatch.direct_off")))
            .child(field(draft));
        let actions = div()
            .flex()
            .gap_3()
            .child(Icon::new(assets::IconName::CornerDownLeft).small())
            .child(Icon::new(assets::IconName::Send).small());
        footer(
            command_strip(div().truncate().child(title), input, actions),
            cx,
        )
    }

    pub(super) fn bottom_command_bar(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(dispatch) = self.terminal_command_bar(win, cx) {
            return dispatch;
        }
        let id = self.active;
        if let Some(slot) = self.files.get_mut(&id)
            && !slot.terminal_tab
            && slot.command.is_none()
            && slot.session.as_ref().is_some_and(|s| s.has_terminal())
            && slot.pane.read(cx).folder().source.is_remote()
        {
            slot.command = Some(CommandLine::new(id, &slot.pane, win, cx));
        }
        if let Some(line) = self.file_command(id, cx) {
            let input = Textarea::new(&line.input)
                .small()
                .aria_label(label("command.title"));
            return self.command_bar(id, line, input, cx);
        }
        // Keep the dock visible for disconnected and virtual tabs. Never run
        // a command against the local directory hidden behind such a tab.
        let available = self.has_command_targets(cx) && !self.dispatch_blocked(cx);
        let connect = self.files.get(&id).is_some_and(|s| {
            s.attempt.is_none()
                && s.resume.is_none()
                && !s.terminal_tab
                && s.session
                    .as_ref()
                    .is_some_and(|s| s.has_terminal() && !s.disconnected())
        });
        let action = if connect {
            "terminal.directory.here"
        } else {
            "command.select_terminal"
        };
        let title = Button::new("command-targets")
            .small()
            .ghost()
            .w_full()
            .icon(assets::IconName::Users)
            .label(label("command.dispatch.recipients"))
            .disabled(!available)
            .on_click(cx.listener(|w, _, win, cx| {
                w.show_recipients(Some(win.mouse_position().x), win, cx)
            }));
        let editor = inactive_field(action, cx);
        let actions = div().when(connect, |d| {
            d.child(
                Button::new("link-terminal")
                    .small()
                    .icon(assets::IconName::SquareTerminal)
                    .label(label("tabs.terminal"))
                    .on_click(cx.listener(move |w, _, win, cx| w.linked_terminal(id, win, cx))),
            )
        });
        command_strip(title, editor, actions)
            .id("offline-command-bar")
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, _, win, cx| {
                    if available {
                        w.show_recipients(Some(win.mouse_position().x), win, cx)
                    }
                }),
            )
            .into_any_element()
    }

    fn terminal_actions(&self, id: PaneId, menu: PopupMenu, cx: &Context<Self>) -> PopupMenu {
        let Some(slot) = self.files.get(&id) else {
            return menu;
        };
        let source = slot.pane.entity_id();
        let action = |key, run: fn(&mut Self, PaneId, &mut Window, &mut Context<Self>)| {
            let owner = cx.weak_entity();
            PopupMenuItem::new(label(key)).on_click(move |_, win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    if w.active == id
                        && w.file_command(id, cx).is_some()
                        && w.files[&id].pane.entity_id() == source
                    {
                        run(w, id, win, cx);
                    }
                });
            })
        };
        if slot.session.is_some() {
            menu.item(action("server.open.new_terminal", Self::open_terminal))
                .item(
                    action("terminal.directory.cd_here", Self::cd_here)
                        .disabled(!self.can_cd_here(id, cx)),
                )
        } else {
            menu.item(action("terminal.directory.here", Self::linked_terminal))
                .item(action("terminal.local.options", |w, id, win, cx| {
                    w.local_terminal_dialog(id, win, cx)
                }))
        }
    }

    fn ssh_options(&self, id: PaneId, cx: &Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        Button::new(("terminal-options", id))
            .small()
            .ghost()
            .icon(IconName::ChevronDown)
            .accessibility_label(label("command.ssh_options"))
            .tooltip(label("command.ssh_options"))
            .dropdown_menu(move |menu, _, cx| {
                let Some(owner) = owner.upgrade() else {
                    return menu;
                };
                owner.update(cx, |w, cx| w.terminal_actions(id, menu, cx))
            })
            .into_any_element()
    }

    fn history_key(&mut self, id: PaneId, older: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.active == id
            && self.file_command(id, cx).is_some_and(|line| {
                let field = line.input.read(cx);
                !field.is_composing() && (line.browsing.is_some() || !field.value().contains('\n'))
            })
            && let Some(line) = self.command_mut()
        {
            line.recall(older, win, cx);
            cx.stop_propagation();
        } else {
            cx.propagate();
        }
    }

    fn command_bar(
        &self,
        id: PaneId,
        command: &CommandLine,
        input: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let context = cx.weak_entity();
        let history = context.clone();
        let linked = self.linked_shell(id, cx).is_some();
        let pane = self.files[&id].pane.read(cx);
        let remote = pane.folder().source.is_remote();
        let terminal = label(if linked {
            "tabs.terminal"
        } else if remote {
            "terminal.layout.open_ssh"
        } else {
            "terminal.directory.here"
        });
        let mut path = self.command_path(id, cx);
        if let Some(session) = self.files[&id].session.as_ref() {
            path = format!("{} · {path}", session.name);
        }
        let available = self.has_command_targets(cx);
        let menu = move |menu: PopupMenu, _: &mut Window, cx: &mut Context<PopupMenu>| {
            let Some(owner) = context.upgrade() else {
                return menu;
            };
            owner.update(cx, |w, cx| {
                let menu = w.terminal_actions(id, menu, cx).separator();
                w.command_menu(id, menu, cx)
            })
        };
        let title = Button::new("command-targets")
            .small()
            .ghost()
            .w_full()
            .icon(assets::IconName::SquareTerminal)
            .tooltip(format!(
                "{path}\n{}",
                label(if available {
                    "command.dispatch.recipients"
                } else {
                    "command.history"
                })
            ))
            .child(
                div()
                    .id(("cwd", id))
                    .test_support()
                    .aria_label(path.clone())
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis_middle()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(format!("{path} >")),
            );
        let title = if available {
            title
                .on_click(cx.listener(|w, _, win, cx| {
                    w.show_recipients(Some(win.mouse_position().x), win, cx)
                }))
                .into_any_element()
        } else {
            title.dropdown_menu(menu.clone()).into_any_element()
        };
        let editor = div()
            .id((
                if remote {
                    "ssh-command"
                } else {
                    "local-command"
                },
                id,
            ))
            .test_support()
            .flex_1()
            .min_w_0()
            .capture_action(
                cx.listener(move |w, _: &MoveDown, win, cx| w.history_key(id, false, win, cx)),
            )
            .capture_action(
                cx.listener(move |w, _: &MoveUp, win, cx| w.history_key(id, true, win, cx)),
            )
            .capture_key_down(cx.listener(move |w, e: &KeyDownEvent, win, cx| {
                if w.active != id || w.file_command(id, cx).is_none() {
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
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(input);
        let actions = div()
            .flex()
            .gap_1()
            .items_center()
            .child(newline_button(&command.input))
            .when(linked && !remote, |bar| {
                bar.child(self.cd_here_button(id, cx))
            })
            .child(
                Button::new(("local-terminal", id))
                    .small()
                    .ghost()
                    .loading(command.opening_ssh)
                    .icon(assets::IconName::SquareTerminal)
                    .accessibility_label(terminal.clone())
                    .tooltip(terminal)
                    .on_click(cx.listener(move |w, _, win, cx| w.linked_terminal(id, win, cx))),
            )
            .when(!remote, |bar| {
                bar.child(
                    Button::new(("terminal-options", id))
                        .small()
                        .ghost()
                        .icon(IconName::ChevronDown)
                        .accessibility_label(label("terminal.local.options"))
                        .tooltip(format!(
                            "{}  {}",
                            label("terminal.local.options"),
                            itinavis::shortcut("Ctrl+Alt+P")
                        ))
                        .on_click(
                            cx.listener(move |w, _, win, cx| w.local_terminal_dialog(id, win, cx)),
                        ),
                )
            })
            .when(remote, |bar| bar.child(self.ssh_options(id, cx)))
            .child(
                Button::new(("command-history", id))
                    .small()
                    .ghost()
                    .icon(assets::IconName::Clock)
                    .accessibility_label(label("command.history"))
                    .tooltip(label("command.history"))
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(owner) = history.upgrade() else {
                            return menu;
                        };
                        owner.update(cx, |w, cx| w.command_menu(id, menu, cx))
                    }),
            );
        let row = command_strip(title, editor, actions).id(("command-bar", id));
        if available {
            row.on_mouse_down(
                MouseButton::Right,
                cx.listener(|w, event: &MouseDownEvent, win, cx| {
                    w.show_recipients(Some(event.position.x), win, cx)
                }),
            )
            .into_any_element()
        } else {
            row.context_menu(menu).into_any_element()
        }
    }

    pub(super) fn run_command(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let text = text.trim();
        if text.is_empty() || !self.active_pane(cx).ready() {
            return false;
        }
        let folder = self.active_pane(cx).folder().clone();
        // A navigation may have completed before its selection event reached the input.
        if folder.source.is_remote()
            || self
                .file_command(self.active, cx)
                .is_none_or(|line| line.folder != folder.path)
        {
            return false;
        }
        if !text.contains(['\n', '\r'])
            && let Some((verb, rest)) = text.split_once(' ')
            && verb.eq_ignore_ascii_case("cd")
        {
            let Some(path) = directory(&folder, rest) else {
                return false;
            };
            self.update_pane(cx, |p, cx| p.go_to(path, cx));
        } else {
            let text = text.to_string();
            self.notice = Some(label("command.running"));
            let job = cx.background_spawn(async move { (execute(&text, &folder.path), folder) });
            cx.spawn(async move |owner, cx| {
                let (result, folder) = job.await;
                let _ = owner.update(cx, |w, cx| {
                    w.notice = Some(
                        result.unwrap_or_else(|e| format!("{} · {e}", label("status.failed"))),
                    );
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
            self.notice = Some(format!("{} · {e}", label("status.failed")));
            cx.notify();
        }
    }

    pub(super) fn view_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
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
                self.notice = Some(format!("{} · {e}", label("plugins.error")));
                cx.notify();
                return;
            }
        };
        self.open_file_plugin(file, plugin, win, cx);
    }

    pub(super) fn open_file_plugin(
        &mut self,
        file: Location,
        plugin: ViewerPlugin,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let threshold = u64::from(self.settings.viewers.download_mib.clamp(1, 256)) << 20;
        if file.source.is_remote() {
            let size = self
                .active_pane(cx)
                .current()
                .filter(|e| e.path == file.path)
                .and_then(|e| e.size);
            if size.is_none_or(|n| n > threshold) {
                self.confirm_external(file, plugin, size, win, cx);
                return;
            }
        }
        self.launch_external(file, plugin, Some(threshold), win, cx);
    }

    fn confirm_external(
        &self,
        file: Location,
        plugin: ViewerPlugin,
        size: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let text = size.map_or_else(
            || label("viewer.external_unknown"),
            |n| {
                label("viewer.external_full")
                    .replace("{size}", &self.settings.viewers.size_units.format(n))
            },
        );
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, file, plugin) = (owner.clone(), file.clone(), plugin.clone());
            dialog
                .confirm()
                .title(label("viewer.media.load"))
                .child(
                    div()
                        .truncate()
                        .child(file.path.to_string_lossy().into_owned()),
                )
                .child(text.clone())
                .footer(buttons("viewer.media.load"))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |workspace, cx| {
                        workspace.launch_external(file.clone(), plugin.clone(), None, win, cx)
                    });
                    true
                })
        });
    }

    fn launch_external(
        &self,
        file: Location,
        plugin: ViewerPlugin,
        budget: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (source, viewer) = (file.clone(), plugin.clone());
        let job = cx.background_spawn(async move {
            let input = if source.source.is_remote() {
                Some(match budget {
                    Some(n) => source.source.preview(&source.path, n + 1)?,
                    None => source.source.open(&source.path)?,
                })
            } else {
                None
            };
            viewer.open_limited(&source.path, input, budget)
        });
        cx.spawn_in(win, async move |owner, cx| {
            if let Err(e) = job.await {
                let _ = owner.update_in(cx, |w, win, cx| {
                    if file.source.is_remote()
                        && budget.is_some()
                        && e.kind() == io::ErrorKind::FileTooLarge
                    {
                        w.confirm_external(file, plugin, None, win, cx);
                        return;
                    }
                    w.notice = Some(format!("{} · {e}", label("plugins.error")));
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
                .title(label("filter.search"))
                .footer(buttons("common.find"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .text_sm()
                        .child(label("filter.name_part"))
                        .child(
                            Input::new(&name)
                                .cleanable(true)
                                .aria_label(label("filter.name_part")),
                        )
                        .child(label("filter.min_bytes"))
                        .child(
                            Input::new(&min)
                                .cleanable(true)
                                .aria_label(label("filter.min_bytes")),
                        )
                        .child(label("editor.find_next")),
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

    pub(super) fn create_folder_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.files[&self.active].pane.clone();
        let view = pane.read(cx);
        if !view.can_create() {
            return;
        }
        let folder = view.folder().clone();
        let title = label("files.folders.name");
        let field = cx.new(|cx| InputState::new(window, cx));
        let focus = field.clone();
        let owner = cx.weak_entity();
        let form = cx.new(|_| PathForm {
            field,
            dialog: None,
            folder,
            pane,
            owner,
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
                .footer(buttons("common.create"))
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
