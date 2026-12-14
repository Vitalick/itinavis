use super::*;
use gpui_kit::component::input::{Editor, EditorState};
use itinavis_files::{Publication, document::Document};
use std::io;
mod search;
#[cfg(test)]
mod tests;

struct Tab {
    doc: Arc<Document>,
    input: Entity<EditorState>,
    compare: Option<(Entity<EditorState>, String)>,
    wrap: bool,
    pattern: String,
}

impl Tab {
    fn title(&self) -> String {
        self.doc
            .file()
            .and_then(|f| f.source.transfer_name(&f.path).ok())
            .map_or_else(|| label("doc_draft"), |s| s.to_string_lossy().to_string())
    }
    fn dirty(&self, cx: &App) -> bool {
        self.doc.body() != self.input.read(cx).value().as_str()
    }
    fn writable(&self) -> bool {
        self.doc.folder.source.publication() != Publication::ReadOnly
    }
}

pub(super) struct Documents {
    owner: WeakEntity<Workspace>,
    tabs: Vec<Tab>,
    active: usize,
    busy: bool,
    notice: String,
}

impl Workspace {
    pub(super) fn edit_document(&mut self, new: bool, cx: &mut Context<Self>) {
        let pane = self.active_pane(cx);
        if new {
            self.present_document(Document::draft(pane.folder().clone()), cx);
        } else if let Some(file) = pane.selected_file() {
            let job = cx.background_spawn(async move { Document::open(file) });
            cx.spawn(async move |owner, cx| {
                let result = job.await;
                let _ = owner.update(cx, |w, cx| match result {
                    Ok(doc) => w.present_document(doc, cx),
                    Err(e) => {
                        w.notice = Some(format!("{} · {e}", label("doc_error")));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn present_document(&mut self, doc: Document, cx: &mut Context<Self>) {
        let mut pending = Some(doc);
        if let Some((handle, editor)) = &self.editor
            && let Some(editor) = editor.upgrade()
        {
            let _ = handle.update(cx, |_, win, cx| {
                win.activate_window();
                editor.update(cx, |ed, cx| ed.add(pending.take().unwrap(), win, cx));
            });
        }
        let Some(doc) = pending else { return };
        let owner = cx.weak_entity();
        let options = WindowOptions {
            window_min_size: Some(size(px(620.), px(360.))),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("Itinavis · {}", label("edit")).into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let open = gpui_kit::open_window(options, cx, move |win, cx| {
            let editor = cx.new(|cx| {
                let mut state = Documents {
                    owner,
                    tabs: vec![],
                    active: 0,
                    busy: false,
                    notice: String::new(),
                };
                state.add(doc, win, cx);
                state
            });
            let closing = editor.downgrade();
            win.on_window_should_close(cx, move |win, cx| {
                closing
                    .update(cx, |ed, cx| ed.close(true, win, cx))
                    .unwrap_or(true)
            });
            editor
        });
        cx.spawn(async move |owner, cx| {
            let result = open.await;
            let _ = owner.update(cx, |w, cx| match result {
                Ok((window, editor)) => w.editor = Some((window, editor.downgrade())),
                Err(e) => {
                    w.notice = Some(e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn first_change(a: &str, b: &str) -> String {
    if a == b {
        return label("doc_equal");
    }
    let line = a
        .split('\n')
        .zip(b.split('\n'))
        .take_while(|(a, b)| a == b)
        .count()
        + 1;
    format!("{} {line}", label("doc_line"))
}

impl Documents {
    fn add(&mut self, doc: Document, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = doc.file()
            && let Some(i) = self.tabs.iter().position(|tab| {
                tab.doc.file().is_some_and(|f| {
                    file.same_storage(f) && file.storage_path() == f.storage_path()
                })
            })
        {
            self.select(i, win, cx);
            return;
        }
        let input = cx.new(|cx| {
            EditorState::new(win, cx)
                .searchable(true)
                .line_number(true)
                .soft_wrap(true)
                .default_value(doc.body().to_owned())
        });
        cx.subscribe(&input, |s, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                s.notice.clear();
                cx.notify();
            }
        })
        .detach();
        self.tabs.push(Tab {
            doc: Arc::new(doc),
            input,
            compare: None,
            wrap: true,
            pattern: String::new(),
        });
        self.select(self.tabs.len() - 1, win, cx);
    }

    fn select(&mut self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        self.active = i;
        self.notice.clear();
        win.focus(&self.tabs[i].input.focus_handle(cx), cx);
        cx.notify();
    }

    fn close(&mut self, all: bool, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        let dirty = self
            .tabs
            .iter()
            .enumerate()
            .any(|(i, t)| (all || i == self.active) && t.dirty(cx));
        if !dirty && (all || self.tabs.len() == 1) {
            return true;
        }
        if !dirty {
            self.remove_tab(win, cx);
            return false;
        }
        let weak = cx.weak_entity();
        win.open_alert_dialog(cx, move |dlg, _, _| {
            let weak = weak.clone();
            dlg.confirm()
                .title(label("doc_unsaved"))
                .button_props(commands::buttons("doc_discard"))
                .on_ok(move |_, win, cx| {
                    let _ = weak.update(cx, |ed, cx| {
                        if all || ed.tabs.len() == 1 {
                            win.remove_window()
                        } else {
                            ed.remove_tab(win, cx)
                        }
                    });
                    true
                })
        });
        false
    }

    fn remove_tab(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.tabs.remove(self.active);
        self.select(self.active.min(self.tabs.len() - 1), win, cx);
    }

    fn save(&mut self, as_copy: bool, win: &mut Window, cx: &mut Context<Self>) {
        let tab = &self.tabs[self.active];
        if self.busy || !tab.writable() {
            return;
        }
        if !as_copy && tab.doc.file().is_some() {
            self.commit(None, win, cx);
            return;
        }
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(label("doc_name")));
        let weak = cx.weak_entity();
        let folder = tab.doc.folder.source.display_path(&tab.doc.folder.path);
        let focus = input.clone();
        win.open_alert_dialog(cx, move |dlg, _, _| {
            let weak = weak.clone();
            let field = input.clone();
            dlg.confirm()
                .title(label("doc_save_as"))
                .button_props(commands::buttons("doc_save"))
                .child(folder.clone())
                .child(Input::new(&input).aria_label(label("doc_name")))
                .on_ok(move |_, win, cx| {
                    let name = field.read(cx).value();
                    if name.is_empty() {
                        return false;
                    }
                    let _ = weak.update(cx, |ed, cx| ed.commit(Some(name.to_string()), win, cx));
                    true
                })
        });
        win.on_next_frame(move |win, cx| focus.update(cx, |i, cx| i.focus(win, cx)));
    }

    fn commit(&mut self, name: Option<String>, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let ix = self.active;
        let doc = self.tabs[ix].doc.clone();
        let body = self.tabs[ix].input.read(cx).value().to_string();
        self.busy = true;
        cx.notify();
        let job = cx.background_spawn(async move { doc.save(&body, name.as_deref()) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |ed, _, cx| {
                ed.busy = false;
                ed.notice = match result {
                    Ok(saved) => {
                        let _ = ed
                            .owner
                            .update(cx, |w, cx| w.refresh_location(&saved.folder, cx));
                        ed.tabs[ix].doc = Arc::new(saved);
                        ed.tabs[ix].compare = None;
                        label("doc_saved")
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => label("doc_conflict"),
                    Err(e) => format!("{} · {e}", label("failed")),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn compare(&mut self, current: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let ix = self.active;
        let tab = &mut self.tabs[ix];
        let doc = tab.doc.clone();
        let key = if current { "doc_current" } else { "doc_base" };
        if tab.compare.as_ref().is_some_and(|(_, k)| *k == key) {
            tab.compare = None;
            cx.notify();
            return;
        }
        self.busy = true;
        cx.notify();
        let job = cx.background_spawn(async move {
            if current && let Some(file) = doc.file() {
                return Document::open(file.clone()).map(|d| d.body().to_owned());
            }
            Ok(doc.body().to_owned())
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |ed, win, cx| {
                ed.busy = false;
                match result {
                    Ok(body) => {
                        ed.tabs[ix].compare = Some((
                            cx.new(|cx| {
                                EditorState::new(win, cx)
                                    .searchable(true)
                                    .line_number(true)
                                    .soft_wrap(ed.tabs[ix].wrap)
                                    .default_value(body)
                            }),
                            key.into(),
                        ));
                        ed.notice.clear();
                    }
                    Err(e) => ed.notice = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("open").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(mut paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let job = cx.background_spawn(async move {
                Document::open(Location {
                    source: Arc::new(LocalFiles),
                    path,
                })
            });
            let result = job.await;
            let _ = owner.update_in(cx, |ed, win, cx| match result {
                Ok(doc) => ed.add(doc, win, cx),
                Err(e) => {
                    ed.notice = format!("{} · {e}", label("doc_error"));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for Documents {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = &self.tabs[self.active];
        let location = tab.doc.file().unwrap_or(&tab.doc.folder);
        let path = location.source.display_path(&location.path);
        let button = |key: &'static str| {
            Button::new(key)
                .small()
                .label(label(key))
                .disabled(self.busy)
        };
        let writable = tab.writable();
        div()
            .size_full()
            .flex()
            .flex_col()
            .p_2()
            .gap_2()
            .text_sm()
            .capture_key_down(cx.listener(|ed, ev: &KeyDownEvent, win, cx| {
                let mods = ev.keystroke.modifiers;
                if (mods.control || mods.secondary(cx))
                    && !mods.alt
                    && ev.keystroke.key == "s"
                    && !win.has_active_dialog(cx)
                {
                    ed.save(mods.shift, win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id("document-tabs")
                    .flex()
                    .gap_1()
                    .overflow_x_scroll()
                    .flex_shrink_0()
                    .children(self.tabs.iter().enumerate().map(|(i, t)| {
                        Button::new(("doc", i))
                            .small()
                            .selected(i == self.active)
                            .label(format!(
                                "{}{}",
                                if t.dirty(cx) { "* " } else { "" },
                                t.title()
                            ))
                            .on_click(cx.listener(move |ed, _, win, cx| ed.select(i, win, cx)))
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .flex_wrap()
                    .child(button("doc_new").on_click(cx.listener(|ed, _, win, cx| {
                        ed.add(
                            Document::draft(ed.tabs[ed.active].doc.folder.clone()),
                            win,
                            cx,
                        )
                    })))
                    .child(button("open").on_click(cx.listener(|ed, _, win, cx| ed.pick(win, cx))))
                    .child(
                        button("doc_save")
                            .primary()
                            .disabled(!writable || self.busy)
                            .tooltip(itinavis::shortcut("Ctrl+S"))
                            .on_click(cx.listener(|ed, _, win, cx| ed.save(false, win, cx))),
                    )
                    .child(
                        button("doc_save_as")
                            .disabled(!writable || self.busy)
                            .tooltip(itinavis::shortcut("Ctrl+Shift+S"))
                            .on_click(cx.listener(|ed, _, win, cx| ed.save(true, win, cx))),
                    )
                    .child(
                        button("doc_base")
                            .on_click(cx.listener(|ed, _, win, cx| ed.compare(false, win, cx))),
                    )
                    .child(button("doc_wrap").selected(tab.wrap).on_click(cx.listener(
                        |ed, _, win, cx| {
                            let tab = &mut ed.tabs[ed.active];
                            tab.wrap = !tab.wrap;
                            for state in std::iter::once(&tab.input)
                                .chain(tab.compare.as_ref().map(|(state, _)| state))
                            {
                                state.update(cx, |s, cx| s.set_soft_wrap(tab.wrap, win, cx));
                            }
                            cx.notify();
                        },
                    )))
                    .child(
                        button("doc_regex")
                            .on_click(cx.listener(|ed, _, win, cx| ed.regex(false, win, cx))),
                    )
                    .when(writable, |d| {
                        d.child(
                            button("doc_regex_replace")
                                .on_click(cx.listener(|ed, _, win, cx| ed.regex(true, win, cx))),
                        )
                    })
                    .when(tab.doc.file().is_some(), |d| {
                        d.child(
                            button("doc_current")
                                .on_click(cx.listener(|ed, _, win, cx| ed.compare(true, win, cx))),
                        )
                    })
                    .child(button("doc_close").on_click(cx.listener(|ed, _, win, cx| {
                        if ed.close(false, win, cx) {
                            win.remove_window()
                        }
                    }))),
            )
            .child(
                div()
                    .text_ellipsis_middle()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(path),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div().flex_1().min_w_0().h_full().child(
                            Editor::new(&tab.input)
                                .h(relative(1.))
                                .readonly(!writable || self.busy),
                        ),
                    )
                    .when_some(tab.compare.as_ref(), |d, (other, _)| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(Editor::new(other).h(relative(1.)).readonly(true)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .child(tab.doc.format())
                    .when(!writable, |d| d.child(label("storage_ro")))
                    .when_some(tab.compare.as_ref(), |d, (other, key)| {
                        d.child(format!(
                            "{} · {}",
                            label(key),
                            first_change(&other.read(cx).value(), &tab.input.read(cx).value())
                        ))
                    })
                    .child(if self.busy {
                        label("working")
                    } else {
                        self.notice.clone()
                    }),
            )
    }
}
