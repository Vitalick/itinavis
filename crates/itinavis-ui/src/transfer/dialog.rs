use super::*;
use crate::controls::{Checkbox, Radio, RadioGroup};
use gpui_kit::base::actions::{Cancel, Confirm};
use gpui_kit::component::{
    dialog::{DialogFooter, DialogId},
    menu::PopupMenuItem,
    tooltip::Tooltip,
};
use itinavis_files::Publication;
use itinavis_ui_components::DropdownMenu;

#[derive(Clone)]
struct Destination {
    folder: Location,
    caption: String,
    label: String,
}

struct TransferForm {
    owner: WeakEntity<Workspace>,
    source: Location,
    source_name: String,
    items: Vec<Entry>,
    more: BTreeMap<PathBuf, Vec<Entry>>,
    action: TaskAction,
    plan: Option<Arc<Manifest>>,
    dialog: Option<DialogId>,
    pending: bool,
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
    delete_permanently: bool,
    skip_permanent_confirmation: bool,
    delete_focus: Option<FocusHandle>,
    error: Option<String>,
}

impl Drop for TransferForm {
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

fn detail(id: &'static str, text: String) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .flex_1()
        .min_w_0()
        .truncate()
        .aria_label(text.clone())
        .child(text.clone())
        .tooltip(move |win, cx| Tooltip::new(text.clone()).build(win, cx))
}

impl TransferForm {
    fn scan(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        let progress = self.scan.clone();
        let source = self.source.clone();
        let items = self.items.clone();
        let task = cx.background_spawn(async move { Manifest::scan(source, items, &progress) });
        cx.spawn_in(win, async move |entity, cx| {
            let result = task.await;
            let _ = entity.update_in(cx, |form, win, cx| {
                if form.scan.cancelled() {
                    return;
                }
                let pending = std::mem::take(&mut form.pending);
                match result {
                    Ok(plan) => {
                        form.plan = Some(Arc::new(plan));
                        if let Some(handle) = &form.delete_focus {
                            handle.focus(win, cx);
                            win.refresh();
                        }
                        if pending
                            && let Some(id) = form.dialog
                            && form.submit(win, cx)
                        {
                            win.close_dialog_by_id(id, cx);
                        }
                    }
                    Err(error) => {
                        form.error = Some(format!("{} · {error}", label("transfer.scan_error")))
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
        if self.pending || self.scan.cancelled() {
            return false;
        }
        let Some(plan) = self.plan.clone() else {
            // Only Copy can be confirmed while scanning. Freeze the reviewed
            // choices until the manifest arrives, or Escape cancels the request.
            if self.action == TaskAction::Copy && self.error.is_none() {
                self.pending = true;
                cx.notify();
            }
            return false;
        };
        let mut options = Options::default();
        let mut action = self.action;
        let target = if self.action == TaskAction::Delete {
            if !self.delete_permanently {
                action = TaskAction::Recycle;
            }
            None
        } else {
            let Some((folder, name, target)) = self.destination(cx) else {
                self.error = Some(label("files.invalid_path"));
                cx.notify();
                return false;
            };
            let duplicate = action == TaskAction::Copy
                && self.source.source.local_staging()
                && folder.source.local_staging()
                && same_folder(&self.source, &folder);
            if self.source.same_storage(&folder)
                && self.items.iter().any(|e| {
                    let physical = self.source.source.storage_path(&e.path);
                    (!duplicate
                        && ((self.items.len() == 1
                            && physical == folder.source.storage_path(&target))
                            || (self.items.len() > 1
                                && self.source.storage_path() == folder.storage_path())))
                        || (e.kind == itinavis_files::Kind::Folder
                            && folder.storage_path().starts_with(&physical))
                })
            {
                self.error = Some(label("transfer.self"));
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
        let submitted = self
            .owner
            .update(cx, |w, cx| {
                let skip_prompt = action == TaskAction::Delete && self.skip_permanent_confirmation;
                if self.remember || skip_prompt {
                    let mut settings = w.settings.clone();
                    if skip_prompt {
                        settings.transfer.confirm_permanent_delete = false;
                    } else {
                        settings.transfer = self.options.clone();
                        settings.transfer.rate_kib = w.settings.transfer.rate_kib;
                        settings.transfer.confirm_permanent_delete =
                            w.settings.transfer.confirm_permanent_delete;
                    }
                    if let Err(e) = settings.save() {
                        self.error = Some(format!("{} · {e}", label("settings.error")));
                        return false;
                    }
                    w.publish_settings(settings, cx);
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
            .unwrap_or(false);
        if submitted && let Some((path, items)) = self.more.pop_first() {
            // Reuse the same modal and keep keyboard focus. Stacking several
            // modal dialogs loses focus after the top one is confirmed.
            self.source_name = path.display().to_string();
            self.source.path = path;
            self.items = items;
            self.plan = None;
            self.scan = Arc::default();
            let name = self.items[0]
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.name
                .update(cx, |input, cx| input.set_value(name, win, cx));
            self.scan(win, cx);
            return false;
        }
        submitted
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
                if key == "transfer.delete.permanent" {
                    form.skip_permanent_confirmation = false;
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
                            .id("transfer.include")
                            .aria_label(label("transfer.include")),
                    )
                    .child(
                        Input::new(&self.exclude)
                            .cleanable(true)
                            .id("transfer.exclude")
                            .aria_label(label("transfer.exclude")),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("transfer.mask_hint")),
            )
            .child(label("transfer.conflict.collision"))
            .child(
                RadioGroup::horizontal("tx-collision")
                    .selected_index(modes.iter().position(|v| *v == self.options.collision))
                    .children(
                        [
                            "transfer.conflict.ask",
                            "transfer.conflict.skip",
                            "transfer.conflict.both",
                        ]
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
                        "transfer.copy.time",
                        |s| &mut s.options.preserve_time,
                        self.options.preserve_time,
                        cx,
                    ))
                    .child(self.check(
                        "transfer.copy.attrs",
                        |s| &mut s.options.preserve_attributes,
                        self.options.preserve_attributes,
                        cx,
                    ))
                },
            )
            .child(self.check(
                "transfer.copy.verify",
                |s| &mut s.options.verify,
                self.options.verify,
                cx,
            ))
            .child(self.check("transfer.remember", |s| &mut s.remember, self.remember, cx))
    }

    fn target_fields(&self, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let choices = self.destinations.clone();
        let selected = self.index;
        let preview = self
            .destination(cx)
            .map(|(folder, _, path)| {
                let result = folder.at(path);
                self.owner
                    .upgrade()
                    .map_or_else(|| display(&result), |w| w.read(cx).describe(&result, cx))
            })
            .unwrap_or_else(|| {
                label(if self.path.read(cx).value().trim().is_empty() {
                    "transfer.actions.explicit_path"
                } else {
                    "files.invalid_path"
                })
            });
        let field = |key: &'static str, input: Input| {
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().w(rems(7.)).flex_shrink_0().child(label(key)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(input.aria_label(label(key)).disabled(self.pending)),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("transfer.to")),
                    )
                    .child(detail(
                        "tx-destination",
                        self.destinations[self.index].caption.clone(),
                    ))
                    .child(
                        Button::new("tx-destinations")
                            .small()
                            .disabled(self.pending)
                            .dropdown_caret(true)
                            .label(label("transfer.choose"))
                            .dropdown_menu(move |mut menu, _, _| {
                                for (index, destination) in choices.iter().enumerate() {
                                    let owner = owner.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(destination.label.clone())
                                            .checked(index == selected)
                                            .on_click(move |_, win, cx| {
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
                                            }),
                                    );
                                }
                                menu.scrollable(true)
                            }),
                    ),
            )
            .child(field(
                "transfer.copy.dest_folder",
                Input::new(&self.path).id("tx-path"),
            ))
            .when(self.items.len() == 1, |d| {
                let name = if self.action == TaskAction::Copy {
                    "transfer.copy.name"
                } else {
                    "files.new_name"
                };
                d.child(field(name, Input::new(&self.name).id("tx-name")))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("transfer.result"))
                    .child(detail("tx-result", preview)),
            )
            .when(self.pending, |d| {
                d.child(
                    div()
                        .id("tx-pending")
                        .test_support()
                        .child(label("transfer.copy.copy_pending")),
                )
            })
            .when(!self.pending, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .child(self.check("transfer.queue.title", |s| &mut s.queue, self.queue, cx))
                        .child(
                            Button::new("tx-advanced")
                                .small()
                                .ghost()
                                .justify_start()
                                .label(label("transfer.advanced"))
                                .icon(if self.advanced {
                                    IconName::ChevronUp
                                } else {
                                    IconName::ChevronDown
                                })
                                .on_click(cx.listener(|form, _, _, cx| {
                                    form.advanced = !form.advanced;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(!self.pending && self.advanced, |d| {
                d.child(self.additional(cx))
            })
    }
}

impl Render for TransferForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self
            .plan
            .as_ref()
            .map_or(self.items.as_slice(), |p| p.entries());
        let info = self.plan.as_ref().map_or_else(
            || label("transfer.queue.scanning"),
            |p| {
                let bytes = p.total.map_or_else(
                    || label("transfer.queue.unknown"),
                    |size| format_size(size, false),
                );
                format!(
                    "{} {} · {} {} · {bytes}",
                    label("transfer.queue.selected"),
                    self.items.len(),
                    label("transfer.queue.total"),
                    entries.len()
                )
            },
        );
        div()
            .flex()
            .flex_col()
            .text_sm()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("transfer.from")),
                    )
                    .child(detail("tx-source", self.source_name.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .when(self.action == TaskAction::Copy, |d| {
                        d.child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label("transfer.copy.items")),
                        )
                    })
                    .child(div().text_color(cx.theme().muted_foreground).child(info)),
            )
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
                                let name = path.display().to_string();
                                div()
                                    .id(("tx-entry", index))
                                    .test_support()
                                    .aria_label(name.clone())
                                    .h_7()
                                    .px_2()
                                    .py_1()
                                    .truncate()
                                    .child(name)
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
                                .label(label("transfer.recovery.retry"))
                                .on_click(cx.listener(|form, _, win, cx| form.scan(win, cx))),
                        )
                    },
                )
            })
            .when(self.action != TaskAction::Delete, |d| {
                d.child(self.target_fields(cx))
            })
            .when(self.action == TaskAction::Delete, |d| {
                let warning = |key| div().text_color(cx.theme().warning).child(label(key));
                // Checkboxes normally claim Enter as a toggle. In this form
                // Space toggles them and Enter confirms the reviewed list.
                let focus = self.delete_focus.clone();
                d.capture_key_down(move |event: &KeyDownEvent, win, cx| {
                    if event.keystroke.key == "enter"
                        && event.keystroke.modifiers == Default::default()
                    {
                        win.prevent_default();
                        cx.stop_propagation();
                        if let Some(handle) = &focus {
                            handle.dispatch_action(&Confirm { secondary: false }, win, cx);
                        }
                    }
                })
                .when(self.items.len() > 1, |d| {
                    d.child(warning("transfer.delete.mass"))
                })
                .when(entries.len() > self.items.len(), |d| {
                    d.child(warning("transfer.delete.tree"))
                })
                .when(self.plan.as_ref().is_some_and(|p| p.protected), |d| {
                    d.child(warning("transfer.delete.protected"))
                })
                .when(self.source.source.can_recycle(), |d| {
                    d.child(self.check(
                        "transfer.delete.permanent",
                        |s| &mut s.delete_permanently,
                        self.delete_permanently,
                        cx,
                    ))
                })
                .when(!self.delete_permanently, |d| {
                    d.child(label("transfer.delete.recycle_hint"))
                })
                .when(self.delete_permanently, |d| {
                    d.child(
                        div()
                            .text_color(cx.theme().danger)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("transfer.delete.warning")),
                    )
                    .when(self.options.confirm_permanent_delete, |d| {
                        d.child(self.check(
                            "transfer.delete.skip_confirmation",
                            |s| &mut s.skip_permanent_confirmation,
                            self.skip_permanent_confirmation,
                            cx,
                        ))
                    })
                })
            })
    }
}

impl Workspace {
    pub(crate) fn copy_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.transfer_dialog(TaskAction::Copy, win, cx);
    }

    pub(crate) fn confirm_move(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.transfer_dialog(TaskAction::Move, win, cx);
    }

    pub(crate) fn confirm_delete(
        &mut self,
        permanent: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = if permanent || !self.active_pane(cx).folder().source.can_recycle() {
            TaskAction::Delete
        } else {
            TaskAction::Recycle
        };
        self.transfer_dialog(action, win, cx);
    }

    pub(crate) fn transfer_source_name(
        &self,
        id: crate::tabs::TabId,
        source: &Location,
        cx: &App,
    ) -> String {
        let slot = &self.files[&id];
        let path = self.describe(source, cx);
        let Some(mut name) = slot.connection_label().or_else(|| slot.title.clone()) else {
            return path;
        };
        if let Some(marker) = slot.privilege_marker(cx)
            && !path.starts_with(&format!("{marker} · "))
        {
            name = format!("{marker} · {name}");
        }
        if path == name || path.starts_with(&format!("{name} · ")) {
            return path;
        }
        format!("{name} · {path}")
    }

    fn transfer_dialog(&mut self, action: TaskAction, win: &mut Window, cx: &mut Context<Self>) {
        if self.files[&self.active].terminal_tab {
            return;
        }
        let pane = self.active_pane(cx);
        let items = pane.selected_items();
        if items.is_empty() {
            return;
        }
        let source = pane.selection_source();
        let source_name = self.transfer_source_name(self.active, &source, cx);
        self.transfer_entries(action, source, source_name, items, win, cx);
    }

    pub(crate) fn transfer_entries(
        &mut self,
        action: TaskAction,
        source: Location,
        source_name: String,
        items: Vec<Entry>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let targets = self.transfer_targets(cx);
        if targets.len() > 1 && !matches!(action, TaskAction::Delete | TaskAction::Recycle) {
            self.pick_destination(
                targets,
                destination::Pending {
                    action,
                    source,
                    source_name,
                    items,
                },
                win,
                cx,
            );
            return;
        }
        let preferred = targets.first().map(|target| target.tab).or_else(|| {
            if action == TaskAction::Copy {
                self.duplicate_target(cx)
            } else {
                None
            }
        });
        self.transfer_entries_to(
            action,
            source,
            source_name,
            items,
            preferred.map(|id| TransferTarget::new(id, None)),
            win,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn transfer_entries_to(
        &self,
        action: TaskAction,
        source: Location,
        source_name: String,
        items: Vec<Entry>,
        target_tab: Option<TransferTarget>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Transfers)
            || (action != TaskAction::Copy && source.source.publication() == Publication::ReadOnly)
        {
            return;
        }
        // The transfer plan validates each direct child against its actual
        // parent. Reuse the multi-folder review used by external drops.
        let mut groups = BTreeMap::<PathBuf, Vec<Entry>>::new();
        let (source, source_name, items) = if items
            .iter()
            .any(|entry| entry.path.parent() != Some(&source.path))
            && self.files.values().any(|slot| {
                let pane = slot.pane.read(cx);
                pane.branch_view()
                    && Arc::ptr_eq(&pane.folder().source, &source.source)
                    && pane.folder().path == source.path
            }) {
            for entry in items {
                let Some(dir) = entry.path.parent() else {
                    return;
                };
                if !dir.starts_with(&source.path)
                    || dir
                        .components()
                        .any(|p| matches!(p, std::path::Component::ParentDir))
                {
                    return;
                }
                groups.entry(dir.to_owned()).or_default().push(entry);
            }
            let Some((folder, entries)) = groups.pop_first() else {
                return;
            };
            let source = source.at(folder);
            let name = self.describe(&source, cx);
            (source, name, entries)
        } else {
            (source, source_name, items)
        };
        // Both shortcuts use the same review. Only the initial checkbox differs.
        let delete_permanently = action == TaskAction::Delete;
        let action = if action == TaskAction::Recycle {
            TaskAction::Delete
        } else {
            action
        };
        // The recycle dialog also selects the deletion method. Never bypass
        // it or turn a failed recycle operation into a permanent deletion.
        if action == TaskAction::Delete
            && !source.source.can_recycle()
            && !self.settings.transfer.confirm_permanent_delete
        {
            if let Some(target) = target_tab {
                groups.extend(target.more);
            }
            let owner = cx.weak_entity();
            win.defer(cx, move |win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    let rest = groups
                        .into_iter()
                        .map(|(path, entries)| (source.at(path), entries));
                    for (folder, entries) in std::iter::once((source.clone(), items)).chain(rest) {
                        w.enqueue_files(Work::PermanentDelete(folder, entries), None, win, cx);
                    }
                });
            });
            return;
        }
        let mut selected = None;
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
                        .is_some_and(|p| p.covers(self.group(id)))
                {
                    continue;
                }
                let folder = pane.folder();
                if target_tab.as_ref().is_some_and(|target| target.tab == id) {
                    selected = Some(destinations.len());
                }
                let title = slot
                    .connection_label()
                    .unwrap_or_else(|| self.display_name(id, cx));
                let name = self.transfer_source_name(id, folder, cx);
                destinations.push(Destination {
                    label: if slot.session.is_some()
                        || slot.title.is_some()
                        || title.is_empty()
                        || title == name
                    {
                        name
                    } else {
                        format!("{title} · {name}")
                    },
                    caption: title,
                    folder: folder.clone(),
                });
                for path in slot.bookmarks.paths(cx) {
                    let bookmark = folder.at(path);
                    if !destinations
                        .iter()
                        .any(|d| same_folder(&d.folder, &bookmark))
                    {
                        destinations.push(Destination {
                            caption: label("bookmarks.title"),
                            label: format!(
                                "{} · {}",
                                label("bookmarks.title"),
                                self.describe(&bookmark, cx)
                            ),
                            folder: bookmark,
                        });
                    }
                }
            }
        }
        // A bookmark and multiple tabs can share both the same Arc and path.
        // Keep the intended tab's label as well as its authenticated source.
        if target_tab.is_some() && selected.is_none() && action != TaskAction::Delete {
            return;
        }
        let preferred = &source;
        let exact = |d: &Destination| {
            Arc::ptr_eq(&d.folder.source, &preferred.source) && d.folder.path == preferred.path
        };
        if action != TaskAction::Delete
            && selected.is_none()
            && preferred.source.publication() != Publication::ReadOnly
            && !destinations.iter().any(exact)
        {
            destinations.push(Destination {
                caption: self.describe(preferred, cx),
                label: self.describe(preferred, cx),
                folder: preferred.clone(),
            });
        }
        let index = selected
            .or_else(|| destinations.iter().position(exact))
            .unwrap_or_default();
        if destinations.is_empty() && action != TaskAction::Delete {
            return;
        }
        let initial = selected
            .map(|i| {
                let base = &destinations[i].folder;
                match target_tab
                    .as_ref()
                    .and_then(|target| target.directory.clone())
                {
                    Some(path) => display(&base.at(path)),
                    _ => display(base),
                }
            })
            .unwrap_or_default();
        let name = items
            .first()
            .and_then(|e| source.source.transfer_name(&e.path).ok())
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("transfer.actions.explicit_path"))
                .default_value(initial)
        });
        let name = cx.new(|cx| InputState::new(win, cx).default_value(name));
        let include = cx.new(|cx| InputState::new(win, cx).placeholder(label("transfer.include")));
        let exclude = cx.new(|cx| InputState::new(win, cx).placeholder(label("transfer.exclude")));
        let owner = cx.weak_entity();
        // A drop already chose the destination. Enter should confirm the
        // move instead of opening the tabs and bookmarks picker.
        let confirm_focus = (matches!(action, TaskAction::Copy | TaskAction::Delete)
            || (action == TaskAction::Move && selected.is_some()))
        .then(|| cx.focus_handle().tab_stop(true));
        let form = cx.new(|cx: &mut Context<TransferForm>| {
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
            TransferForm {
                owner,
                delete_permanently,
                source,
                source_name,
                items,
                more: {
                    if let Some(target) = target_tab {
                        groups.extend(target.more);
                    }
                    groups
                },
                action,
                plan: None,
                dialog: None,
                pending: false,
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
                skip_permanent_confirmation: false,
                delete_focus: confirm_focus
                    .clone()
                    .filter(|_| action == TaskAction::Delete),
                error: None,
            }
        });
        let key = match action {
            TaskAction::Copy => "common.copy",
            TaskAction::Move => "common.move",
            _ => "common.delete",
        };
        let focus = confirm_focus.clone();
        let view = form.clone();
        let id = win.open_alert_dialog(cx, move |dialog, win, cx| {
            let form = view.clone();
            dialog
                .confirm()
                .width(win.rem_size() * 52.)
                .title(label(if action == TaskAction::Copy {
                    "transfer.copy.title"
                } else {
                    key
                }))
                .footer(commands::buttons(key))
                .when_some(focus.clone(), |dialog, handle| {
                    let cancel = handle.clone();
                    dialog.footer(
                        DialogFooter::new()
                            .child(
                                Button::new("cancel")
                                    .label(label("common.cancel"))
                                    .on_click(move |_, win, cx| {
                                        cancel.dispatch_action(&Cancel, win, cx)
                                    }),
                            )
                            .child(
                                Button::new("ok")
                                    .when(action == TaskAction::Delete, |b| {
                                        b.danger()
                                            .label(label("transfer.delete.confirm"))
                                            .disabled(form.read(cx).plan.is_none())
                                    })
                                    .when(action != TaskAction::Delete, |b| {
                                        b.primary()
                                            .label(label(key))
                                            .disabled(form.read(cx).pending)
                                    })
                                    .track_focus(&handle)
                                    .on_click(move |_, win, cx| {
                                        handle.dispatch_action(
                                            &Confirm { secondary: false },
                                            win,
                                            cx,
                                        )
                                    }),
                            ),
                    )
                })
                .child(form.clone())
                .on_close({
                    let scan = form.read(cx).scan.clone();
                    move |_, _, _| scan.cancel()
                })
                .on_ok(move |_, win, cx| form.update(cx, |form, cx| form.submit(win, cx)))
        });
        form.update(cx, |form, cx| {
            form.dialog = Some(id);
            form.scan(win, cx);
        });
        if action != TaskAction::Delete
            && let Some(handle) = confirm_focus
        {
            handle.focus(win, cx);
        }
    }
}
