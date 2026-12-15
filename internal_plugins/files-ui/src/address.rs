//! Address editing stays in the pane. A failed LIST leaves the draft and cursor intact.
use super::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};

pub(super) struct Editor {
    field: Entity<InputState>,
    previous: Option<FocusHandle>,
    window: AnyWindowHandle,
    pending: bool,
    _events: Subscription,
}

/// Resolve a directory in this source without interpreting remote paths on the host.
pub fn directory(folder: &Location, text: &str) -> Option<PathBuf> {
    let text = text.trim().trim_matches('"');
    if text.is_empty() || text.contains(['\0', '\n', '\r']) {
        return None;
    }
    if text.contains("://") {
        return folder.source.resolve_uri(text);
    }
    if !folder.source.is_remote() {
        let path = if text == "~" {
            dirs::home_dir()?
        } else if let Some(below) = text
            .strip_prefix("~/")
            .or_else(|| cfg!(windows).then(|| text.strip_prefix("~\\")).flatten())
        {
            dirs::home_dir()?.join(below)
        } else {
            folder.path.join(text)
        };
        // Surface a root escape as invalid input, rather than silently accepting it.
        let mut clean = PathBuf::new();
        for component in path.components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    if !clean.pop() {
                        return None;
                    }
                }
                other => clean.push(other.as_os_str()),
            }
        }
        return Some(clean);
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
                if !path.pop() {
                    return None;
                }
            }
            _ if part.contains('\\') || Path::new(part).file_name() != Some(part.as_ref()) => {
                return None;
            }
            _ => path.push(part),
        }
    }
    Some(path)
}

impl FilePane {
    pub fn edit_path(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PaneEvent::Activate);
        if self.address.is_none() {
            let path = self.path_label(self.displayed_path());
            let field = cx.new(|cx| InputState::new(win, cx).default_value(path));
            let events =
                cx.subscribe_in(
                    &field,
                    win,
                    |pane, field, event: &InputEvent, _, cx| match event {
                        InputEvent::PressEnter { .. } => {
                            let value = field.read(cx).value();
                            let text = value.trim();
                            if let Some(address) = text
                                .strip_prefix("ssh://")
                                .or_else(|| text.strip_prefix("sftp://"))
                            {
                                let name = address.split('/').next().unwrap_or_default();
                                if !name.is_empty()
                                    && !name.contains(['@', ':'])
                                    && !text.contains(['\n', '\r', '\0', '?', '#'])
                                {
                                    pane.finish_address(cx);
                                    cx.emit(PaneEvent::OpenServer(text.to_owned()));
                                    return;
                                }
                            } else if let Some(path) =
                                directory(&pane.folder.at(pane.displayed_path().to_owned()), text)
                            {
                                if let Some(editor) = &mut pane.address {
                                    editor.pending = true;
                                }
                                let cursor = (pane.folder.path.parent() == Some(&path))
                                    .then(|| pane.folder.path.clone());
                                pane.navigate(path, cursor, cx);
                                if pane.load.is_none()
                                    && let Some(editor) = &mut pane.address
                                {
                                    editor.pending = false;
                                }
                                return;
                            }
                            pane.error = Some(label("invalid_path"));
                            cx.notify();
                        }
                        InputEvent::Change => pane.cancel_submission(cx),
                        InputEvent::Blur if pane.address.as_ref().is_some_and(|e| !e.pending) => {
                            pane.address = None;
                            cx.notify();
                        }
                        InputEvent::Focus => cx.emit(PaneEvent::Activate),
                        _ => {}
                    },
                );
            self.address = Some(Editor {
                field,
                previous: win.focused(cx),
                window: win.window_handle(),
                pending: false,
                _events: events,
            });
        }
        if let Some(editor) = &self.address {
            editor.field.update(cx, |f, cx| {
                f.focus(win, cx);
                f.select_all(win, cx);
            });
        }
        cx.notify();
    }

    fn cancel_submission(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.address
            && std::mem::take(&mut editor.pending)
        {
            self.load = None;
            cx.emit(PaneEvent::Selection);
        }
        self.retry = None;
        self.error = None;
        cx.notify();
    }

    pub(super) fn finish_address(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.address.take()
            && let Some(previous) = editor.previous
        {
            cx.defer(move |cx| {
                let _ = editor.window.update(cx, |_, win, cx| {
                    if editor.field.focus_handle(cx).is_focused(win) {
                        win.focus(&previous, cx);
                    }
                });
            });
        }
        cx.notify();
    }

    pub(super) fn failed_address(&mut self) {
        if let Some(editor) = &mut self.address {
            editor.pending = false;
        }
    }

    pub(super) fn address_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let editor = self.address.as_ref()?;
        Some(
            div()
                .flex()
                .items_center()
                .size_full()
                .min_w_0()
                .px_2()
                .capture_key_down(cx.listener(|pane, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        pane.cancel_submission(cx);
                        pane.finish_address(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    Input::new(&editor.field)
                        .id("address-input")
                        .aria_label(label("open_path"))
                        .small(),
                ),
        )
    }
}
