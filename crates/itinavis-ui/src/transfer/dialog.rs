use super::*;
use crate::controls::{Checkbox, Radio, RadioGroup};
use gpui_kit::component::{
    button::ButtonVariant,
    menu::{DropdownMenu, PopupMenuItem},
    tooltip::Tooltip,
};
use itinavis_files::Publication;

#[derive(Clone)]
struct Destination {
    folder: Location,
    label: String,
}

struct Form {
    owner: WeakEntity<Workspace>,
    source: Location,
    source_name: String,
    items: Vec<Entry>,
    action: TaskAction,
    plan: Option<Arc<Manifest>>,
    scan: Arc<CopyProgress>,
    destinations: Vec<Destination>,
    index: usize,
    path: Entity<InputState>,
    name: Entity<InputState>,
    include: Entity<InputState>,
    exclude: Entity<InputState>,
    options: settings::TransferSettings,
    advanced: bool,
    queue: bool,
    remember: bool,
    recycle: bool,
    permanent: bool,
    error: Option<String>,
}

impl Drop for Form {
    fn drop(&mut self) {
        self.scan.cancel();
    }
}

fn display(folder: &Location) -> String {
    if folder.source.virtual_directories() {
        return folder.source.display_path(&folder.path);
    }
    if folder.source.is_remote() {
        folder.path.to_string_lossy().replace('\\', "/")
    } else {
        folder.path.display().to_string()
    }
}

impl Form {
    fn scan(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let progress = self.scan.clone();
        let source = self.source.clone();
        let items = self.items.clone();
        let task = cx.background_spawn(async move { Manifest::scan(source, items, &progress) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |form, cx| {
                match result {
                    Ok(plan) => form.plan = Some(Arc::new(plan)),
                    Err(error) => {
                        form.error = Some(format!("{} · {error}", label("tx_scan_error")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn destination(&self, cx: &App) -> Option<(Location, Option<String>, PathBuf)> {
        let base = &self.destinations.get(self.index)?.folder;
        let text = self.path.read(cx).value();
        if text.trim().is_empty() {
            return None;
        }
        let folder = if text.as_str() == display(base) {
            base.clone()
        } else {
            base.at(commands::directory(base, &text)?)
        };
        let [item] = self.items.as_slice() else {
            return Some((folder.clone(), None, folder.path));
        };
        let name = self.name.read(cx).value();
        let original = self.source.source.transfer_name(&item.path).ok()?;
        let new_name = (original.to_string_lossy() != name.as_str()).then(|| name.to_string());
        let target = folder
            .source
            .child(
                &folder.path,
                new_name
                    .as_deref()
                    .map_or(original.as_os_str(), std::ffi::OsStr::new),
            )
            .ok()?;
        Some((folder, new_name, target))
    }

    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(plan) = self.plan.clone() else {
            return false;
        };
        let mut options = Options::default();
        let mut action = self.action;
        let target = if self.action == TaskAction::Delete {
            if self.recycle {
                action = TaskAction::Recycle;
            } else if !self.permanent {
                self.error = Some(label("tx_confirm_permanent"));
                cx.notify();
                return false;
            }
            None
        } else {
            let Some((folder, name, target)) = self.destination(cx) else {
                self.error = Some(label("invalid_path"));
                cx.notify();
                return false;
            };
            if self.source.same_storage(&folder)
                && self.items.iter().any(|e| {
                    let physical = self.source.source.storage_path(&e.path);
                    (self.items.len() == 1 && physical == folder.source.storage_path(&target))
                        || (self.items.len() > 1
                            && self.source.storage_path() == folder.storage_path())
                        || (e.kind == itinavis_files::Kind::Folder
                            && folder.storage_path().starts_with(&physical))
                })
            {
                self.error = Some(label("tx_self"));
                cx.notify();
                return false;
            }
            options.name = name;
            options.include = self.include.read(cx).value().to_string();
            options.exclude = self.exclude.read(cx).value().to_string();
            options.verify = self.options.verify;
            if folder.source.publication() == Publication::Staged {
                options.preserve_time = self.options.preserve_time;
                options.preserve_attributes = self.options.preserve_attributes;
            }
            options.collision = match self.options.collision {
                settings::Collision::Ask => Collision::Ask,
                settings::Collision::Skip => Collision::Skip,
                settings::Collision::Both => Collision::KeepBoth,
            };
            Some(folder)
        };
        self.owner
            .update(cx, |w, cx| {
                if self.remember {
                    let mut settings = w.settings.clone();
                    settings.transfer = self.options.clone();
                    settings.transfer.rate_kib = w.settings.transfer.rate_kib;
                    if let Err(e) = settings.save() {
                        self.error = Some(format!("{} · {e}", label("settings_error")));
                        return false;
                    }
                    w.settings = settings;
                }
                w.enqueue(
                    Transfer {
                        manifest: plan,
                        target,
                        action,
                        options,
                        queued: self.queue,
                    },
                    win,
                    cx,
                );
                true
            })
            .unwrap_or(false)
    }

    fn check(
        &self,
        key: &'static str,
        field: fn(&mut Self) -> &mut bool,
        value: bool,
        cx: &Context<Self>,
    ) -> Checkbox {
        Checkbox::new(key)
            .label(label(key))
            .checked(value)
            .on_change(cx.listener(move |form, checked, _, cx| {
                *field(form) = *checked;
                if key == "tx_recycle" {
                    form.permanent = false;
                }
                if form.plan.is_some() {
                    form.error = None;
                }
                cx.notify();
            }))
    }

    fn additional(&self, cx: &Context<Self>) -> Div {
        use settings::Collision::*;
        let modes = [Ask, Skip, Both];
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        Input::new(&self.include)
                            .cleanable(true)
                            .id("tx_include")
                            .aria_label(label("tx_include")),
                    )
                    .child(
                        Input::new(&self.exclude)
                            .cleanable(true)
                            .id("tx_exclude")
                            .aria_label(label("tx_exclude")),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("tx_mask_hint")),
            )
            .child(label("tx_collision"))
            .child(
                RadioGroup::horizontal("tx-collision")
                    .selected_index(modes.iter().position(|v| *v == self.options.collision))
                    .children(
                        ["tx_ask", "tx_skip", "tx_both"]
                            .map(|key| Radio::new(key).label(label(key))),
                    )
                    .on_change(cx.listener(move |form, ix, _, cx| {
                        form.options.collision = modes[*ix];
                        cx.notify();
                    })),
            )
            .when(
                self.destinations[self.index].folder.source.publication() == Publication::Staged,
                |view| {
                    view.child(self.check(
                        "tx_time",
                        |s| &mut s.options.preserve_time,
                        self.options.preserve_time,
                        cx,
                    ))
                    .child(self.check(
                        "tx_attrs",
                        |s| &mut s.options.preserve_attributes,
                        self.options.preserve_attributes,
                        cx,
                    ))
                },
            )
            .child(self.check(
                "tx_verify",
                |s| &mut s.options.verify,
                self.options.verify,
                cx,
            ))
            .child(self.check("tx_remember", |s| &mut s.remember, self.remember, cx))
    }

    fn target_fields(&self, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let choices = self.destinations.clone();
        let preview = self
            .destination(cx)
            .map(|(folder, _, path)| display(&folder.at(path)))
            .unwrap_or_else(|| {
                label(if self.path.read(cx).value().trim().is_empty() {
                    "explicit_path"
                } else {
                    "invalid_path"
                })
            });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(label("to"))
                    .child(
                        Button::new("tx-destinations")
                            .small()
                            .icon(IconName::ChevronDown)
                            .label(label("tx_choose"))
                            .dropdown_menu(move |mut menu, _, _| {
                                for (index, destination) in choices.iter().enumerate() {
                                    let owner = owner.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(destination.label.clone()).on_click(
                                            move |_, win, cx| {
                                                let _ = owner.update(cx, |form, cx| {
                                                    let text =
                                                        display(&form.destinations[index].folder);
                                                    form.index = index;
                                                    form.path.update(cx, |input, cx| {
                                                        input.set_value(text, win, cx)
                                                    });
                                                    if form.plan.is_some() {
                                                        form.error = None;
                                                    }
                                                    cx.notify();
                                                });
                                            },
                                        ),
                                    );
                                }
                                menu
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(self.destinations[self.index].label.clone()),
                    ),
            )
            .child(Input::new(&self.path).id("tx-path").aria_label(label("to")))
            .when(self.items.len() == 1, |d| {
                d.child(
                    Input::new(&self.name)
                        .id("tx-name")
                        .aria_label(label("new_name")),
                )
            })
            .child(
                div()
                    .text_color(cx.theme().link)
                    .child(format!("{} · {preview}", label("tx_result"))),
            )
            .child(self.check("tx_queue", |s| &mut s.queue, self.queue, cx))
            .child(
                Button::new("tx-advanced")
                    .small()
                    .ghost()
                    .justify_start()
                    .label(label("tx_advanced"))
                    .icon(if self.advanced {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .on_click(cx.listener(|form, _, _, cx| {
                        form.advanced = !form.advanced;
                        cx.notify();
                    })),
            )
            .when(self.advanced, |d| d.child(self.additional(cx)))
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self
            .plan
            .as_ref()
            .map_or(self.items.as_slice(), |p| p.entries());
        let info = self.plan.as_ref().map_or_else(
            || label("tx_scanning"),
            |p| {
                let bytes = p
                    .total
                    .map_or_else(|| label("tx_unknown"), |size| format_size(size, false));
                format!(
                    "{} {} · {} {} · {bytes}",
                    label("tx_selected"),
                    self.items.len(),
                    label("tx_total"),
                    entries.len()
                )
            },
        );
        div()
            .flex()
            .flex_col()
            .text_sm()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                "{} · {}",
                label("from"),
                self.source_name
            )))
            .child(info)
            .child(
                uniform_list(
                    "tx-selection",
                    entries.len(),
                    cx.processor(|form, range: std::ops::Range<usize>, _, _| {
                        let entries = form
                            .plan
                            .as_ref()
                            .map_or(form.items.as_slice(), |p| p.entries());
                        range
                            .map(|index| {
                                let item = &entries[index];
                                let path = item
                                    .path
                                    .strip_prefix(&form.source.path)
                                    .unwrap_or(&item.path);
                                let full = item.path.display().to_string();
                                div()
                                    .id(("tx-entry", index))
                                    .h_7()
                                    .px_2()
                                    .py_1()
                                    .truncate()
                                    .child(path.display().to_string())
                                    .tooltip(move |win, cx| {
                                        Tooltip::new(full.clone()).build(win, cx)
                                    })
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .h(rems(entries.len().min(4) as f32 * 1.75))
                .bg(cx.theme().muted),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e)).when(
                    self.plan.is_none(),
                    |d| {
                        d.child(
                            Button::new("tx-retry-scan")
                                .label(label("tx_retry"))
                                .on_click(cx.listener(|form, _, _, cx| form.scan(cx))),
                        )
                    },
                )
            })
            .when(self.action != TaskAction::Delete, |d| {
                d.child(self.target_fields(cx))
            })
            .when(self.action == TaskAction::Delete, |d| {
                let warning = |key| div().text_color(cx.theme().warning).child(label(key));
                d.when(self.items.len() > 1, |d| d.child(warning("tx_mass")))
                    .when(entries.len() > self.items.len(), |d| {
                        d.child(warning("tx_tree"))
                    })
                    .when(self.plan.as_ref().is_some_and(|p| p.protected), |d| {
                        d.child(warning("tx_protected"))
                    })
                    .when(self.source.source.can_recycle(), |d| {
                        d.child(self.check("tx_recycle", |s| &mut s.recycle, self.recycle, cx))
                    })
                    .when(self.recycle, |d| d.child(label("tx_recycle_hint")))
                    .when(!self.recycle, |d| {
                        d.child(
                            div()
                                .text_color(cx.theme().danger)
                                .child(label("permanent")),
                        )
                        .child(self.check(
                            "tx_confirm_permanent",
                            |s| &mut s.permanent,
                            self.permanent,
                            cx,
                        ))
                    })
            })
    }
}

impl Workspace {
    pub(crate) fn copy_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.transfer_dialog(TaskAction::Copy, win, cx);
    }

    pub(crate) fn confirm_file(&mut self, delete: bool, win: &mut Window, cx: &mut Context<Self>) {
        self.transfer_dialog(
            if delete {
                TaskAction::Delete
            } else {
                TaskAction::Move
            },
            win,
            cx,
        );
    }

    fn transfer_dialog(&self, action: TaskAction, win: &mut Window, cx: &mut Context<Self>) {
        if self.files[&self.active].terminal_tab {
            return;
        }
        let pane = self.active_pane(cx);
        let items = pane.selected_items();
        if items.is_empty() {
            return;
        }
        let source = pane.folder().clone();
        let source_name = self.describe(&source, cx);
        self.transfer_entries(action, source, source_name, items, win, cx);
    }

    pub(crate) fn transfer_entries(
        &self,
        action: TaskAction,
        source: Location,
        source_name: String,
        items: Vec<Entry>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action != TaskAction::Copy && source.source.publication() == Publication::ReadOnly {
            return;
        }
        let mut destinations = Vec::new();
        if action != TaskAction::Delete {
            for (&id, slot) in &self.files {
                let pane = slot.pane.read(cx);
                if slot.terminal_tab
                    || slot.attempt.is_some()
                    || slot.resume.is_some()
                    || slot.session.as_ref().is_some_and(|s| s.disconnected())
                    || pane.is_computer()
                    || pane.folder().source.publication() == Publication::ReadOnly
                    || !pane.ready()
                    || self
                        .preview
                        .as_ref()
                        .is_some_and(|p| p.target == self.group(id))
                {
                    continue;
                }
                let folder = pane.folder();
                let title = slot.title.as_deref().unwrap_or_default();
                let name = self.describe(folder, cx);
                destinations.push(Destination {
                    label: if title.is_empty() {
                        name
                    } else {
                        format!("{title} · {name}")
                    },
                    folder: folder.clone(),
                });
                for path in slot.bookmarks.paths(cx) {
                    let bookmark = folder.at(path);
                    if !destinations
                        .iter()
                        .any(|d| same_folder(&d.folder, &bookmark))
                    {
                        destinations.push(Destination {
                            label: format!(
                                "{} · {}",
                                label("bookmarks"),
                                self.describe(&bookmark, cx)
                            ),
                            folder: bookmark,
                        });
                    }
                }
            }
        }
        let neighbor = self.destination(cx);
        let preferred = neighbor.unwrap_or(&source);
        if action != TaskAction::Delete
            && preferred.source.publication() != Publication::ReadOnly
            && !destinations
                .iter()
                .any(|d| same_folder(&d.folder, preferred))
        {
            destinations.push(Destination {
                label: self.describe(preferred, cx),
                folder: preferred.clone(),
            });
        }
        let index = destinations
            .iter()
            .position(|d| same_folder(&d.folder, preferred))
            .unwrap_or_default();
        if destinations.is_empty() && action != TaskAction::Delete {
            return;
        }
        let initial = neighbor.map(display).unwrap_or_default();
        let name = items
            .first()
            .and_then(|e| source.source.transfer_name(&e.path).ok())
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("explicit_path"))
                .default_value(initial)
        });
        let name = cx.new(|cx| InputState::new(win, cx).default_value(name));
        let include = cx.new(|cx| InputState::new(win, cx).placeholder(label("tx_include")));
        let exclude = cx.new(|cx| InputState::new(win, cx).placeholder(label("tx_exclude")));
        let owner = cx.weak_entity();
        let form = cx.new(|cx: &mut Context<Form>| {
            for input in [&path, &name] {
                cx.subscribe(input, |form, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        if form.plan.is_some() {
                            form.error = None;
                        }
                        cx.notify();
                    }
                })
                .detach();
            }
            Form {
                owner,
                recycle: source.source.can_recycle(),
                source,
                source_name,
                items,
                action,
                plan: None,
                scan: Arc::default(),
                destinations,
                index,
                path,
                name,
                include,
                exclude,
                options: self.settings.transfer.clone(),
                advanced: false,
                queue: false,
                remember: false,
                permanent: false,
                error: None,
            }
        });
        form.update(cx, |form, cx| form.scan(cx));
        let key = match action {
            TaskAction::Copy => "copy",
            TaskAction::Move => "move",
            _ => "delete",
        };
        win.open_alert_dialog(cx, move |dialog, win, _| {
            let form = form.clone();
            let props = if action == TaskAction::Delete {
                commands::buttons(key).ok_variant(ButtonVariant::Danger)
            } else {
                commands::buttons(key)
            };
            dialog
                .confirm()
                .width(win.rem_size() * 52.)
                .title(label(key))
                .button_props(props)
                .child(form.clone())
                .on_ok(move |_, win, cx| form.update(cx, |form, cx| form.submit(win, cx)))
        });
    }
}
