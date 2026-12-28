//! An edit belongs to one entry, irrespective of how its row is sorted or drawn.
use super::*;
use gpui_kit::component::input::{InputEvent, InputState};
use itinavis_ui_components::Input;
use std::ffi::OsStr;

pub(super) struct Editor {
    path: PathBuf,
    field: Entity<InputState>,
    pub(super) error: Option<String>,
    pub(super) busy: bool,
    _events: Subscription,
}

impl FilePane {
    pub fn begin_rename(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.rename.is_some() || !self.writable() || !self.has_single_selection() {
            return;
        }
        let Some(entry) = self.selected_items().pop() else {
            return;
        };
        let row = if self.current_folder_marked() {
            Row::Parent
        } else if let Some(index) = self.entries.iter().position(|e| e.path == entry.path) {
            Row::Entry(index)
        } else {
            return;
        };
        let Ok(name) = self.folder.source.transfer_name(&entry.path) else {
            return;
        };
        let Some(name) = name.to_str() else {
            self.error = Some(label("files.name_invalid"));
            cx.notify();
            return;
        };
        let field = cx.new(|cx| InputState::new(win, cx).default_value(name.to_owned()));
        self.choose(row, cx);
        let events = cx.subscribe_in(&field, win, |pane, field, event: &InputEvent, _, cx| {
            let Some(edit) = &mut pane.rename else { return };
            if edit.busy || edit.field != *field {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => pane.submit_rename(cx),
                InputEvent::Change => {
                    if edit.error.take().is_some() {
                        cx.notify();
                    }
                }
                InputEvent::Blur => {
                    pane.rename = None;
                    cx.notify();
                }
                _ => {}
            }
        });
        self.rename = Some(Editor {
            path: entry.path,
            field: field.clone(),
            busy: false,
            error: None,
            _events: events,
        });
        field.update(cx, |f, cx| {
            f.focus(win, cx);
            f.select_all(win, cx);
        });
        cx.notify();
    }

    fn finish_rename(&mut self, cx: &mut Context<Self>) {
        self.rename = None;
        cx.emit(PaneEvent::FocusList);
        cx.notify();
    }

    fn submit_rename(&mut self, cx: &mut Context<Self>) {
        let folder = self.selection_source();
        let Some(edit) = &mut self.rename else { return };
        let name = edit.field.read(cx).value();
        let Ok(destination) = folder.source.child(
            edit.path.parent().unwrap_or(&folder.path),
            OsStr::new(name.as_str()),
        ) else {
            edit.error = Some(label("files.name_invalid"));
            cx.notify();
            return;
        };
        if destination == edit.path {
            self.finish_rename(cx);
            return;
        }
        edit.busy = true;
        edit.error = None;
        let field = edit.field.clone();
        let original = folder.at(edit.path.clone());
        let renamed_folder = self
            .folder
            .same_location(&original)
            .then(|| original.clone());
        let job = cx.background_spawn(async move { original.rename(OsStr::new(name.as_str())) });
        cx.spawn(async move |pane, cx| {
            let result = job.await;
            let _ = pane.update(cx, |pane, cx| {
                let current = pane.rename.as_mut().filter(|e| e.field == field);
                match result {
                    Ok(target) => {
                        if current.is_some() {
                            pane.finish_rename(cx);
                            if renamed_folder
                                .as_ref()
                                .is_some_and(|dir| pane.folder.same_location(dir))
                            {
                                pane.go_to(target.clone(), cx);
                            }
                        }
                        cx.emit(PaneEvent::Renamed(folder, Some(target)));
                    }
                    Err(e) => {
                        let message = if e.kind() == std::io::ErrorKind::AlreadyExists {
                            label("files.name_exists")
                        } else {
                            format!("{} · {e}", label("files.path_error"))
                        };
                        if let Some(edit) = current {
                            edit.busy = false;
                            edit.error = Some(message);
                        } else {
                            pane.error = Some(message);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn editable_name(
        &self,
        entry: Option<&Entry>,
        title: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(edit) = self
            .rename
            .as_ref()
            .filter(|e| entry.map_or(&self.folder.path, |item| &item.path) == &e.path)
        else {
            return title.into_any_element();
        };
        div()
            .id("rename-cell")
            .flex_1()
            .min_w_0()
            .capture_key_down(cx.listener(|pane, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    if pane.rename.as_ref().is_some_and(|edit| !edit.busy) {
                        pane.finish_rename(cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Input::new(&edit.field)
                    .id("path-entry")
                    .aria_label(label("files.new_name"))
                    .small()
                    .disabled(edit.busy),
            )
            .into_any_element()
    }
}
