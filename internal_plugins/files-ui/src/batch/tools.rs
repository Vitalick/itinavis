use super::*;
use std::sync::Mutex;

type Presets = BTreeMap<String, Pattern>;
pub(super) struct Change {
    name: String,
    expected: Option<Pattern>,
    next: Option<Pattern>,
}

fn persist(change: Option<Change>) -> io::Result<Presets> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = itinavis_config::config_file("rename-presets.json")?;
    let mut saved: Presets = itinavis_config::read_json(&path)?;
    if let Some(change) = change {
        if saved.get(&change.name) != change.expected.as_ref() {
            return Err(io::Error::other(label("search.preset.conflict")));
        }
        if let Some(pattern) = change.next {
            saved.insert(change.name, pattern);
        } else {
            saved.remove(&change.name);
        }
        itinavis_config::write_json(&path, &saved)?;
    }
    Ok(saved)
}

#[derive(Clone, Copy)]
enum ListAction {
    Load,
    Edit,
    Choose,
}

impl Batch {
    pub(super) fn sync_presets(&self, change: Option<Change>, cx: &mut Context<Self>) {
        let job = cx.background_spawn(async move { persist(change) });
        cx.spawn(async move |this, cx| {
            let saved = job.await;
            let _ = this.update(cx, |s, cx| {
                match saved {
                    Ok(saved) => s.presets = saved,
                    Err(e) => s.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn store(&mut self, delete_preset: bool, cx: &mut Context<Self>) {
        let name = self.text(7, cx).trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            self.error = Some(label("search.preset.invalid"));
            cx.notify();
            return;
        }
        let expected = self.presets.get(&name).cloned();
        if delete_preset && expected.is_none() {
            return;
        }
        self.sync_presets(
            Some(Change {
                name,
                expected,
                next: (!delete_preset).then(|| self.pattern.clone()),
            }),
            cx,
        );
    }
    pub(super) fn preset_row(&self, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let name = self.text(7, cx);
        let exists = self.presets.contains_key(name.trim());
        div()
            .flex()
            .gap_1()
            .items_center()
            .flex_wrap()
            .child(
                Button::new("batch-load")
                    .small()
                    .label(label("batch.templates"))
                    .dropdown_caret(true)
                    .disabled(self.presets.is_empty() || self.busy)
                    .dropdown_menu(move |mut menu, _, cx| {
                        if let Some(view) = owner.upgrade() {
                            for key in view.read(cx).presets.keys() {
                                let view = view.clone();
                                let key = key.clone();
                                menu = menu.item(PopupMenuItem::new(key.clone()).on_click(
                                    move |_, win, cx| {
                                        view.update(cx, |s, cx| {
                                            if let Some(pattern) = s.presets.get(&key).cloned() {
                                                s.inputs[7].update(cx, |field, cx| {
                                                    field.set_value(key.clone(), win, cx)
                                                });
                                                s.set_pattern(pattern, win, cx);
                                            }
                                        })
                                    },
                                ));
                            }
                        }
                        menu.scrollable(true)
                    }),
            )
            .child(div().min_w_32().flex_1().child(self.input(7)))
            .child(
                Button::new("batch-save")
                    .small()
                    .label(label(if exists {
                        "search.preset.replace"
                    } else {
                        "search.preset.save"
                    }))
                    .disabled(
                        self.busy
                            || self.pending
                            || self.manual.is_some()
                            || self.preview.names.is_empty(),
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.store(false, cx))),
            )
            .child(
                Button::new("batch-delete")
                    .small()
                    .ghost()
                    .label(label("search.preset.remove"))
                    .disabled(!exists || self.busy)
                    .on_click(cx.listener(|s, _, _, cx| s.store(true, cx))),
            )
    }

    pub(super) fn list_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        Button::new("batch-list")
            .small()
            .compact()
            .label(label("batch.names.list"))
            .dropdown_caret(true)
            .disabled(self.busy || self.pending || self.loading_names)
            .dropdown_menu(move |mut menu, _, _| {
                for (id, action) in [
                    ("batch.names.import", ListAction::Load),
                    ("batch.names.edit", ListAction::Edit),
                    ("batch.names.choose", ListAction::Choose),
                ] {
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(label(id)).on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |s, cx| s.list(action, win, cx));
                    }));
                }
                menu
            })
    }

    fn list(&mut self, action: ListAction, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.pending || self.loading_names {
            return;
        }
        let load = matches!(action, ListAction::Load);
        let existing = matches!(action, ListAction::Edit)
            .then(|| self.editor.clone())
            .flatten();
        let picker = existing.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(
                    label(if load {
                        "batch.names.import"
                    } else {
                        "batch.names.choose"
                    })
                    .into(),
                ),
            })
        });
        let names = if let Some(list) = &self.manual {
            list.clone()
        } else if self.preview.names.len() == self.items.len() {
            self.preview.names.clone()
        } else {
            self.items.iter().map(filename).collect()
        };
        let revision = self.revision;
        cx.spawn_in(win, async move |owner, cx| {
            let path = if let Some(picker) = picker {
                match picker.await {
                    Ok(Ok(Some(paths))) => paths.into_iter().next(),
                    Ok(Err(e)) => {
                        let _ = owner.update(cx, |s, cx| {
                            s.error = Some(e.to_string());
                            cx.notify()
                        });
                        None
                    }
                    _ => None,
                }
            } else {
                existing
            };
            let Some(path) = path else { return };
            let allowed = owner
                .update_in(cx, |s, win, cx| {
                    if s.busy || s.revision != revision {
                        return false;
                    }
                    if !load {
                        s.editor = Some(path.clone());
                    }
                    if matches!(action, ListAction::Choose) {
                        s.status = Some(path.display().to_string());
                        cx.notify();
                        return false;
                    }
                    s.status = Some(label(if load {
                        "status.working"
                    } else {
                        "batch.names.wait"
                    }));
                    s.loading_names = true;
                    if s.focus_handle.contains_focused(win, cx) {
                        win.focus(&s.focus_handle, cx);
                    }
                    s.preview = Preview::default();
                    s.error = None;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !allowed {
                return;
            }
            let result = cx
                .background_spawn(async move {
                    if load {
                        names::read(&path, names.len())
                    } else {
                        names::edit(&path, &names)
                    }
                })
                .await;
            let _ = owner.update(cx, |s, cx| {
                if s.revision != revision || s.busy {
                    return;
                }
                s.status = None;
                s.loading_names = false;
                match result {
                    Ok(names) => {
                        s.manual = Some(names);
                        s.recalculate(cx);
                    }
                    Err(e) => {
                        // Keep the last editable list even if the editor exited
                        // without saving. The failed import must never run.
                        if s.manual.is_some() {
                            s.recalculate(cx);
                        }
                        s.error = Some(e.to_string());
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
}
