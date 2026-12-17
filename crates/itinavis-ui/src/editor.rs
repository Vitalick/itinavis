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
    save_error: Option<String>,
}

impl Tab {
    fn title(&self) -> String {
        self.doc
            .file()
            .and_then(|f| f.source.transfer_name(&f.path).ok())
            .map_or_else(
                || label("editor.draft"),
                |s| s.to_string_lossy().to_string(),
            )
    }
    fn dirty(&self, cx: &App) -> bool {
        self.doc.body() != self.input.read(cx).value().as_str()
    }
    fn writable(&self) -> bool {
        self.doc.folder.source.publication() != Publication::ReadOnly
    }

    fn elevated(&self) -> bool {
        self.doc.folder.source.is_elevated()
    }
}

fn same_document(open: &Location, requested: &Location) -> bool {
    // A transfer endpoint identifies storage, not a login. Reusing an editor
    // across different SFTP channels would send saves via the original handle,
    // even after an explicit switch to or from sudo or a reconnect.
    let same_channel = Arc::ptr_eq(&open.source, &requested.source)
        || (!open.source.is_remote() && !requested.source.is_remote());
    same_channel && open.storage_path() == requested.storage_path()
}

pub(super) struct Documents {
    owner: WeakEntity<Workspace>,
    tabs: Vec<Tab>,
    active: usize,
    pub(super) busy: bool,
    notice: String,
    preview: Option<Entity<PreviewPane>>,
    rules: itinavis_viewer::document::Rules,
}

impl Workspace {
    pub(super) fn edit_document(&mut self, new: bool, win: &mut Window, cx: &mut Context<Self>) {
        let pane = self.active_pane(cx);
        if new {
            self.present_document(Document::draft(pane.folder().clone()), win, cx);
        } else if let Some(file) = pane.selected_file() {
            if let Some(editor) = &self.editor
                && let Some(i) = editor.read(cx).index_of(&file)
            {
                editor.update(cx, |ed, cx| ed.select(i, win, cx));
                self.show_documents(cx);
                return;
            }
            let size = pane.current().and_then(|e| e.size);
            let budget = u64::from(self.settings.viewers.download_mib.clamp(1, 256)) << 20;
            if file.source.is_remote() && size.is_none_or(|n| n > budget) {
                self.confirm_edit(file, size, win, cx);
            } else {
                let budget = file.source.is_remote().then_some(budget);
                self.read_document(file, budget, win, cx);
            }
        }
    }

    fn confirm_edit(
        &self,
        file: Location,
        size: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let explanation = size.map_or_else(
            || label("editor.load_unknown"),
            |n| {
                label("editor.load_full")
                    .replace("{size}", &self.settings.viewers.size_units.format(n))
            },
        );
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, file) = (owner.clone(), file.clone());
            dialog
                .confirm()
                .title(label("common.edit"))
                .child(div().truncate().child(file.display_path()))
                .child(explanation.clone())
                .footer(commands::buttons("common.open"))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| w.read_document(file.clone(), None, win, cx));
                    true
                })
        });
    }

    fn read_document(
        &self,
        file: Location,
        budget: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = self.active;
        let target = file.clone();
        let job = cx.background_spawn(async move { Document::open_bounded(target, budget) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                if w.active != source || !w.files.contains_key(&source) {
                    return;
                }
                match result {
                    Ok(doc) => w.present_document(doc, win, cx),
                    #[cfg(windows)]
                    Err(e) if file.local_access_denied(&e) && !administrator::active() => {
                        w.offer_admin(administrator::Target::Edit(file.path), win, cx);
                    }
                    Err(e) if e.kind() == io::ErrorKind::QuotaExceeded && budget.is_some() => {
                        w.confirm_edit(file, None, win, cx);
                    }
                    Err(e) => {
                        w.notice = Some(format!("{} · {e}", label("editor.versions.error")));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn present_document(&mut self, doc: Document, win: &mut Window, cx: &mut Context<Self>) {
        let editor = if let Some(editor) = &self.editor {
            editor.clone()
        } else {
            let owner = cx.weak_entity();
            let editor = cx.new(|_| Documents {
                owner,
                tabs: vec![],
                active: 0,
                busy: false,
                notice: String::new(),
                preview: None,
                rules: self.settings.viewers.clone(),
            });
            cx.subscribe_in(&editor, win, |w, _, _: &Closed, win, cx| {
                w.editor = None;
                if w.preview.as_ref().is_some_and(|p| p.editing) {
                    w.dismiss_preview();
                    win.focus(&w.focus, cx);
                }
                cx.notify();
            })
            .detach();
            self.editor = Some(editor.clone());
            editor
        };
        editor.update(cx, |ed, cx| ed.add(doc, win, cx));
        self.show_documents(cx);
    }

    pub(super) fn show_documents(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_none() || self.files.is_empty() {
            return;
        }
        if let Some(link) = &mut self.preview
            && link.source == self.active
        {
            if !link.editing {
                link.editing = true;
                link.pane.update(cx, |pane, cx| pane.show(None, cx));
            }
            cx.notify();
            return;
        }
        self.dismiss_preview();
        self.attach_preview(None, true, cx);
    }
}

struct Closed;
impl EventEmitter<Closed> for Documents {}

fn first_change(a: &str, b: &str) -> String {
    if a == b {
        return label("editor.versions.equal");
    }
    let line = a
        .split('\n')
        .zip(b.split('\n'))
        .take_while(|(a, b)| a == b)
        .count()
        + 1;
    format!("{} {line}", label("editor.versions.line"))
}

impl Documents {
    pub(super) fn configure(
        &mut self,
        rules: itinavis_viewer::document::Rules,
        cx: &mut Context<Self>,
    ) {
        self.rules = rules;
        if let Some(preview) = &self.preview {
            preview.update(cx, |pane, cx| {
                pane.configure(self.rules.clone());
                cx.notify();
            });
        }
        cx.notify();
    }

    pub(super) fn dirty_names(&self, cx: &App) -> Vec<String> {
        self.tabs
            .iter()
            .filter(|tab| tab.dirty(cx))
            .map(Tab::title)
            .collect()
    }

    fn index_of(&self, file: &Location) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.doc.file().is_some_and(|f| same_document(f, file)))
    }

    fn toggle_mode(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let tab = &self.tabs[self.active];
        if self.preview.take().is_some() {
            win.focus(&tab.input.focus_handle(cx), cx);
        } else {
            let body = tab.input.read(cx).value();
            let file = tab.doc.file().cloned();
            let name = tab.title();
            self.preview = Some(cx.new(|cx| {
                let mut pane = PreviewPane::new(Arc::default());
                pane.configure(self.rules.clone());
                pane.show_draft(file, name, body, cx);
                pane
            }));
        }
        cx.notify();
    }

    fn add(&mut self, doc: Document, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = doc.file()
            && let Some(i) = self.index_of(file)
        {
            self.select(i, win, cx);
            return;
        }
        let input = cx.new(|cx| {
            let mut editor = EditorState::new(win, cx)
                .searchable(true)
                .line_number(true)
                .soft_wrap(true)
                .default_value(doc.body().to_owned());
            if let Some(file) = doc.file() {
                itinavis_viewer_ui::highlight_editor(&file.path, &mut editor, cx);
            }
            editor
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
            save_error: None,
        });
        self.select(self.tabs.len() - 1, win, cx);
    }

    fn select(&mut self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        self.preview = None;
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
                .title(label("editor.unsaved"))
                .footer(commands::buttons("editor.discard"))
                .on_ok(move |_, win, cx| {
                    let _ = weak.update(cx, |ed, cx| {
                        if all || ed.tabs.len() == 1 {
                            cx.emit(Closed)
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
        if !as_copy && let Some(file) = tab.doc.file() {
            let weak = cx.weak_entity();
            let input = tab.input.entity_id();
            let target = if tab.elevated() {
                format!("SUDO · {}", file.display_path())
            } else {
                file.display_path()
            };
            win.open_alert_dialog(cx, move |dialog, _, _| {
                let weak = weak.clone();
                dialog
                    .confirm()
                    .title(label("editor.confirm_save"))
                    .child(target.clone())
                    .footer(commands::buttons("editor.save"))
                    .on_ok(move |_, win, cx| {
                        let _ = weak.update(cx, |ed, cx| {
                            if ed.tabs[ed.active].input.entity_id() == input {
                                ed.commit(None, win, cx);
                            }
                        });
                        true
                    })
            });
            return;
        }
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(label("editor.name")));
        let weak = cx.weak_entity();
        let folder = if tab.elevated() {
            format!("SUDO · {}", tab.doc.folder.display_path())
        } else {
            tab.doc.folder.display_path()
        };
        let document = tab.input.entity_id();
        let focus = input.clone();
        win.open_alert_dialog(cx, move |dlg, _, _| {
            let weak = weak.clone();
            let field = input.clone();
            dlg.confirm()
                .title(label("editor.save_as"))
                .footer(commands::buttons("editor.save"))
                .child(folder.clone())
                .child(Input::new(&input).aria_label(label("editor.name")))
                .on_ok(move |_, win, cx| {
                    let name = field.read(cx).value();
                    if name.is_empty() {
                        return false;
                    }
                    let _ = weak.update(cx, |ed, cx| {
                        if ed.tabs[ed.active].input.entity_id() == document {
                            ed.commit(Some(name.to_string()), win, cx);
                        }
                    });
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
        self.tabs[ix].save_error = None;
        self.notice.clear();
        self.busy = true;
        cx.notify();
        let job = cx.background_spawn(async move { doc.save(&body, name.as_deref()) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |ed, win, cx| {
                ed.busy = false;
                ed.notice = match result {
                    Ok(saved) => {
                        if let Some(file) = saved.file() {
                            ed.tabs[ix].input.update(cx, |input, cx| {
                                itinavis_viewer_ui::highlight_editor(&file.path, input, cx);
                            });
                        }
                        let _ = ed
                            .owner
                            .update(cx, |w, cx| w.refresh_location(&saved.folder, cx));
                        ed.tabs[ix].doc = Arc::new(saved);
                        ed.tabs[ix].compare = None;
                        label("editor.versions.saved")
                    }
                    Err(e) => {
                        let error = match e.kind() {
                            io::ErrorKind::AlreadyExists => label("editor.versions.conflict"),
                            io::ErrorKind::PermissionDenied
                                if ed.tabs[ix].doc.folder.source.publication()
                                    == Publication::Staged =>
                            {
                                format!("{} · {e}", label("editor.versions.save_denied"))
                            }
                            _ => format!("{} · {e}", label("editor.versions.save_error")),
                        };
                        ed.tabs[ix].save_error = Some(error);
                        String::new()
                    }
                };
                if ed.active == ix
                    && ed.preview.is_none()
                    && !win.has_active_dialog(cx)
                    && ed.owner.upgrade().is_some_and(|workspace| {
                        workspace
                            .read(cx)
                            .preview
                            .as_ref()
                            .is_some_and(|p| p.editing)
                    })
                {
                    win.focus(&ed.tabs[ix].input.focus_handle(cx), cx);
                }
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
        let key = if current {
            "editor.versions.current"
        } else {
            "editor.versions.base"
        };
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
                                let mut editor = EditorState::new(win, cx)
                                    .searchable(true)
                                    .line_number(true)
                                    .soft_wrap(ed.tabs[ix].wrap)
                                    .default_value(body);
                                if let Some(file) = ed.tabs[ix].doc.file() {
                                    itinavis_viewer_ui::highlight_editor(
                                        &file.path,
                                        &mut editor,
                                        cx,
                                    );
                                }
                                editor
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
            prompt: Some(label("common.open").into()),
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
                    ed.notice = format!("{} · {e}", label("editor.versions.error"));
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
        let path = location.display_path();
        let button = |key: &'static str| {
            Button::new(key)
                .small()
                .label(label(key))
                .disabled(self.busy)
        };
        let writable = tab.writable();
        let surface = div()
            .size_full()
            .flex()
            .flex_col()
            .p_2()
            .gap_2()
            .text_sm()
            .bg(cx.theme().background)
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
                                "{}{}{}",
                                if t.dirty(cx) { "* " } else { "" },
                                if t.elevated() { "SUDO · " } else { "" },
                                t.title()
                            ))
                            .on_click(cx.listener(move |ed, _, win, cx| ed.select(i, win, cx)))
                    })),
            )
            .when_some(tab.save_error.clone(), |d, error| {
                d.child(
                    div()
                        .id("doc-save-error")
                        .test_support()
                        .flex_shrink_0()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            });
        if let Some(preview) = &self.preview {
            return surface
                .when(self.busy || !self.notice.is_empty(), |d| {
                    d.child(if self.busy {
                        label("status.working")
                    } else {
                        self.notice.clone()
                    })
                })
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            button("common.edit")
                                .on_click(cx.listener(|ed, _, win, cx| ed.toggle_mode(win, cx))),
                        )
                        .child(
                            button("editor.close").on_click(cx.listener(|ed, _, win, cx| {
                                if ed.close(false, win, cx) {
                                    cx.emit(Closed);
                                }
                            })),
                        ),
                )
                .child(div().flex_1().min_h_0().child(preview.clone()));
        }
        surface
            .child(
                div()
                    .flex()
                    .gap_1()
                    .flex_wrap()
                    .when(
                        itinavis_plugins::enabled(itinavis_plugins::Plugin::Viewer),
                        |d| {
                            d.child(
                                button("common.preview").on_click(
                                    cx.listener(|ed, _, win, cx| ed.toggle_mode(win, cx)),
                                ),
                            )
                        },
                    )
                    .child(button("editor.new").on_click(cx.listener(|ed, _, win, cx| {
                        ed.add(
                            Document::draft(ed.tabs[ed.active].doc.folder.clone()),
                            win,
                            cx,
                        )
                    })))
                    .child(
                        button("common.open")
                            .on_click(cx.listener(|ed, _, win, cx| ed.pick(win, cx))),
                    )
                    .child(
                        button("editor.save")
                            .primary()
                            .disabled(!writable || self.busy)
                            .tooltip(itinavis::shortcut("Ctrl+S"))
                            .on_click(cx.listener(|ed, _, win, cx| ed.save(false, win, cx))),
                    )
                    .child(
                        button("editor.save_as")
                            .disabled(!writable || self.busy)
                            .tooltip(itinavis::shortcut("Ctrl+Shift+S"))
                            .on_click(cx.listener(|ed, _, win, cx| ed.save(true, win, cx))),
                    )
                    .child(
                        button("editor.versions.base")
                            .on_click(cx.listener(|ed, _, win, cx| ed.compare(false, win, cx))),
                    )
                    .child(
                        button("editor.wrap")
                            .selected(tab.wrap)
                            .on_click(cx.listener(|ed, _, win, cx| {
                                let tab = &mut ed.tabs[ed.active];
                                tab.wrap = !tab.wrap;
                                for state in std::iter::once(&tab.input)
                                    .chain(tab.compare.as_ref().map(|(state, _)| state))
                                {
                                    state.update(cx, |s, cx| s.set_soft_wrap(tab.wrap, win, cx));
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        button("editor.search.regex")
                            .on_click(cx.listener(|ed, _, win, cx| ed.regex(false, win, cx))),
                    )
                    .when(writable, |d| {
                        d.child(
                            button("editor.search.regex_replace")
                                .on_click(cx.listener(|ed, _, win, cx| ed.regex(true, win, cx))),
                        )
                    })
                    .when(tab.doc.file().is_some(), |d| {
                        d.child(
                            button("editor.versions.current")
                                .on_click(cx.listener(|ed, _, win, cx| ed.compare(true, win, cx))),
                        )
                    })
                    .child(
                        button("editor.close").on_click(cx.listener(|ed, _, win, cx| {
                            if ed.close(false, win, cx) {
                                cx.emit(Closed)
                            }
                        })),
                    ),
            )
            .child(
                div()
                    .text_ellipsis_middle()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .when(tab.elevated(), |d| {
                        d.text_color(cx.theme().danger).child("SUDO · ")
                    })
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
                    .when(!writable, |d| d.child(label("storage.ro")))
                    .when_some(tab.compare.as_ref(), |d, (other, key)| {
                        d.child(format!(
                            "{} · {}",
                            label(key),
                            first_change(&other.read(cx).value(), &tab.input.read(cx).value())
                        ))
                    })
                    .child(if self.busy {
                        label("status.working")
                    } else {
                        self.notice.clone()
                    }),
            )
    }
}
