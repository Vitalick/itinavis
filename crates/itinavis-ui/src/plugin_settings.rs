//! The running registry is immutable. Only Save changes the next launch.
use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::{dialog::DialogId, scroll::ScrollableElement, tooltip::Tooltip};
use itinavis_plugins::{Addon, Entry, disabled, registry, save_disabled};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
};

#[derive(Clone, Default)]
struct Choices {
    original: BTreeSet<String>,
    excluded: BTreeSet<String>,
}

impl Choices {
    fn new(original: BTreeSet<String>) -> Self {
        Self {
            excluded: original.clone(),
            original,
        }
    }

    fn change(&mut self, entry: &Entry, load: bool) {
        if !entry.configurable() {
            return;
        }
        if load {
            self.excluded.remove(&entry.id);
        } else {
            self.excluded.insert(entry.id.clone());
        }
    }

    fn changed(&self) -> bool {
        self.original != self.excluded
    }

    fn merge(&self, mut current: BTreeSet<String>) -> BTreeSet<String> {
        // A second window may have changed the same list while this one
        // was open. Preserve unknown IDs and other windows' unrelated edits.
        for id in self.excluded.difference(&self.original) {
            current.insert(id.clone());
        }
        for id in self.original.difference(&self.excluded) {
            current.remove(id);
        }
        current
    }

    fn save(self) -> io::Result<()> {
        save_disabled(&self.merge(disabled()?))
    }
}

fn kind(entry: &Entry) -> String {
    label(match entry.kind {
        "filesystem" => "plugins_filesystem",
        "terminal" => "plugins_terminal",
        "interface" => "plugins_interface",
        "lister" => "plugins_lister",
        "archive" => "plugins_archive",
        "content" => "plugins_content",
        "multi" => "plugins_multi",
        _ => return entry.kind.to_owned(),
    })
}

pub(crate) fn status(entry: &Entry) -> String {
    let mut text = label(match entry.status {
        "ready" if entry.builtin => "plugins_builtin",
        "ready" => "plugins_loaded",
        "disabled" => "plugins_disabled",
        "dependency" => "plugins_blocked",
        "missing" => "plugins_missing",
        "incompatible" => "plugins_incompatible",
        _ => "plugins_invalid",
    });
    if !entry.blocked_by.is_empty() {
        text.push_str(" · ");
        text.push_str(&entry.blocked_by.join(", "));
    }
    text
}

fn matches(entry: &Entry, addon: Option<&Addon>, query: &str) -> bool {
    query.is_empty()
        || entry.id.to_lowercase().contains(query)
        || entry
            .native_plugin()
            .is_some_and(|p| p.library_name().contains(query))
        || kind(entry).to_lowercase().contains(query)
        || status(entry).to_lowercase().contains(query)
        || addon.is_some_and(|a| a.title.to_lowercase().contains(query))
        || entry
            .requires
            .iter()
            .chain(&entry.optional)
            .any(|s| s.to_lowercase().contains(query))
}

fn can_run(kind: &str, has_file: bool) -> bool {
    has_file || matches!(kind, "interface" | "terminal" | "filesystem")
}

struct PluginSettings {
    owner: WeakEntity<Workspace>,
    addons: BTreeMap<&'static str, &'static Addon>,
    filter: Entity<InputState>,
    choices: Option<Choices>,
    dialog: Option<DialogId>,
    saving: bool,
    error: Option<String>,
}

impl PluginSettings {
    fn new(owner: WeakEntity<Workspace>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(win, cx).placeholder(label("plugins_filter")));
        cx.subscribe(&filter, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let read = cx.background_spawn(async { disabled() });
        cx.spawn(async move |owner, cx| {
            let result = read.await;
            let _ = owner.update(cx, |form, cx| {
                match result {
                    Ok(ids) => form.choices = Some(Choices::new(ids)),
                    Err(error) => {
                        form.error = Some(format!("{} · {error}", label("plugins_read_error")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        let addons = registry()
            .addons()
            .iter()
            .map(|a| (a.id.as_str(), a))
            .collect();
        Self {
            owner,
            addons,
            filter,
            choices: None,
            dialog: None,
            saving: false,
            error: None,
        }
    }

    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(choices) = self.choices.clone().filter(|c| !self.saving && c.changed()) else {
            return;
        };
        self.saving = true;
        self.error = None;
        cx.notify();
        let write = cx.background_spawn(async move { choices.save() });
        cx.spawn_in(win, async move |owner, cx| {
            let result = write.await;
            let _ = owner.update_in(cx, |form, win, cx| {
                form.saving = false;
                match result {
                    Ok(()) => {
                        if let Some(id) = form.dialog {
                            win.close_dialog_by_id(id, cx);
                        }
                    }
                    Err(error) => {
                        form.error = Some(format!("{} · {error}", label("plugins_write_error")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_folder(&mut self, cx: &mut Context<Self>) {
        let path = &registry().directory;
        if !path.is_absolute() {
            self.error = Some(label("plugins_directory_error"));
            cx.notify();
            return;
        }
        if let Err(error) = std::fs::create_dir_all(path) {
            self.error = Some(format!("{} · {error}", label("plugins_directory_error")));
            cx.notify();
            return;
        }
        cx.open_with_system(path);
    }

    fn row(
        &self,
        entry: &'static Entry,
        file: Option<&Path>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let enabled = self
            .choices
            .as_ref()
            .map_or(entry.enabled, |c| !c.excluded.contains(&entry.id));
        let color = match entry.status {
            "ready" if !entry.builtin => theme.success,
            "ready" | "disabled" => theme.muted_foreground,
            "dependency" => theme.warning,
            _ => theme.danger,
        };
        let id = &entry.id;
        let addon = self.addons.get(id.as_str());
        let name = if let Some(plugin) = entry.native_plugin() {
            format!("{}-{id}", plugin.kind())
        } else {
            addon
                .filter(|a| a.title != *id)
                .map_or_else(|| id.clone(), |a| format!("{} · {id}", a.title))
        };
        let mut metadata = kind(entry);
        if entry.version != 0 {
            metadata.push_str(&format!(" · v{}", entry.version));
        }
        let line = |key: &'static str, text: String| {
            div()
                .id(SharedString::from(format!("plugin-{key}-{id}")))
                .min_w_0()
                .truncate()
                .child(text.clone())
                .tooltip(move |win, cx| Tooltip::new(text.clone()).build(win, cx))
        };
        let mut info = div().flex_1().min_w_0().flex().flex_col().gap_0p5().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(line("name", name).font_weight(FontWeight::SEMIBOLD))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(metadata),
                ),
        );
        for (key, deps) in [
            ("plugins_required", &entry.requires),
            ("plugins_optional", &entry.optional),
        ] {
            if !deps.is_empty() {
                info = info.child(
                    line(key, format!("{} · {}", label(key), deps.join(", ")))
                        .text_xs()
                        .text_color(theme.muted_foreground),
                );
            }
        }
        div()
            .id(SharedString::from(format!("plugin-row-{id}")))
            .test_support()
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py_2()
            .text_sm()
            .border_b_1()
            .border_color(theme.border.opacity(0.7))
            .child(
                Checkbox::new(SharedString::from(format!("plugin-check-{id}")))
                    .checked(enabled)
                    .disabled(!entry.configurable() || self.saving || self.choices.is_none())
                    .accessibility_label(format!("{} · {id}", label("plugins_load")))
                    .on_change(cx.listener(move |form, checked, _, cx| {
                        if let Some(choices) = &mut form.choices {
                            choices.change(entry, *checked);
                            cx.notify();
                        }
                    })),
            )
            .child(info)
            .child(
                line("status", status(entry))
                    .max_w(relative(0.43))
                    .text_color(color),
            )
            .when(
                entry.enabled && addon.is_some_and(|a| a.can_launch()),
                |row| {
                    let matching =
                        file.is_some_and(|path| addon.is_some_and(|a| a.matches_path(path)));
                    let ready = can_run(entry.kind, matching);
                    let hint = if !ready && file.is_some() {
                        "plugin_file_required"
                    } else if !ready {
                        "plugins_need_file"
                    } else if file.is_none() || matches!(entry.kind, "terminal" | "filesystem") {
                        "plugins_run_alone"
                    } else {
                        "plugins_run_hint"
                    };
                    row.child(
                        Button::new(SharedString::from(format!("plugin-run-{id}")))
                            .small()
                            .label(label("plugins_run"))
                            .accessibility_label(format!("{} · {id}", label("plugins_run")))
                            .tooltip(label(hint))
                            .disabled(!ready || self.saving)
                            .on_click(cx.listener(move |form, _, win, cx| {
                                let _ = form.owner.update(cx, |w, cx| w.run_addon(id, win, cx));
                            })),
                    )
                },
            )
    }
}

impl Render for PluginSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.filter.read(cx).value().trim().to_lowercase();
        let registry = registry();
        let visible = registry
            .entries()
            .iter()
            .filter(|entry| matches(entry, self.addons.get(entry.id.as_str()).copied(), &query))
            .collect::<Vec<_>>();
        let owner = self.owner.upgrade();
        let file = owner.as_ref().and_then(|w| w.read(cx).addon_file(cx));
        let muted = cx.theme().muted_foreground;
        let folder = registry.directory.display().to_string();
        div()
            .id("plugins-dialog")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.filter)
                                .id("plugins-filter")
                                .aria_label(label("plugins_filter"))
                                .cleanable(true),
                        ),
                    )
                    .child(
                        Button::new("plugins-directory")
                            .icon(assets::IconName::FolderOpen)
                            .label(label("plugins_folder"))
                            .tooltip(format!("{folder}\n{}", label("plugins_trust")))
                            .on_click(cx.listener(|form, _, _, cx| form.open_folder(cx))),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(label("plugins_restart")),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .size_full()
                            .overflow_y_scrollbar()
                            .when(visible.is_empty(), |d| {
                                d.child(
                                    div()
                                        .p_3()
                                        .text_sm()
                                        .text_color(muted)
                                        .child(label("doc_no_matches")),
                                )
                            })
                            .children(visible.into_iter().map(|entry| self.row(entry, file, cx))),
                    ),
            )
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_sm().text_color(cx.theme().danger).child(error))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("plugins-cancel")
                            .disabled(self.saving)
                            .label(label("cancel"))
                            .on_click(|_, win, cx| win.close_dialog(cx)),
                    )
                    .child(
                        Button::new("plugins-save")
                            .primary()
                            .label(label("doc_save"))
                            .disabled(
                                self.saving || !self.choices.as_ref().is_some_and(Choices::changed),
                            )
                            .on_click(cx.listener(|form, _, win, cx| form.submit(win, cx))),
                    ),
            )
    }
}

impl Workspace {
    pub(crate) fn addon_file_available(&self, cx: &App) -> bool {
        self.addon_file(cx).is_some()
    }

    fn addon_file<'a>(&'a self, cx: &'a App) -> Option<&'a Path> {
        let slot = self.files.get(&self.active)?;
        let pane = slot.pane.read(cx);
        if slot.terminal_tab
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || pane.folder().source.is_remote()
            || !pane.ready()
        {
            return None;
        }
        pane.selected_file_path()
    }

    pub(crate) fn show_plugins(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let form = cx.new(|cx| PluginSettings::new(owner, win, cx));
        let content = form.clone();
        let id = win.open_dialog(cx, move |dialog, win, _| {
            let form = content.clone();
            let cancel = content.clone();
            let viewport = win.viewport_size();
            let rem = win.rem_size();
            dialog
                .centered()
                .overlay_closable(false)
                .title(label("plugins_status"))
                .width((viewport.width - rem * 2.).min(rem * 52.))
                .h((viewport.height - rem * 2.).min(rem * 44.))
                .content(move |body, _, _| body.min_h_0().overflow_hidden().child(form.clone()))
                .on_cancel(move |_, _, cx| !cancel.read(cx).saving)
                .on_ok(|_, _, _| false)
        });
        form.update(cx, |s, _| s.dialog = Some(id));
        win.on_next_frame(move |win, cx| {
            let filter = form.read(cx).filter.clone();
            filter.update(cx, |f, cx| f.focus(win, cx));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{BTreeSet, Choices, Entry, can_run, matches, status};

    fn sample() -> Entry {
        Entry {
            id: "archive-zip".into(),
            kind: "archive",
            builtin: false,
            version: 1,
            enabled: false,
            status: "dependency",
            requires: vec!["files".into()],
            optional: vec!["viewer".into()],
            blocked_by: vec!["files".into()],
        }
    }

    #[test]
    fn plugin_draft_preserves_unrelated_changes_and_builtin_state() {
        let mut entry = sample();
        let mut draft = Choices::new(BTreeSet::from(["old".to_owned()]));
        draft.change(&entry, false);
        assert!(draft.changed());
        let mut disk = BTreeSet::from(["other-window".to_owned()]);
        disk = draft.merge(disk);
        assert_eq!(
            disk,
            BTreeSet::from(["other-window".to_owned(), entry.id.clone()])
        );
        draft.change(&entry, true);
        assert!(!draft.changed());
        let mut fresh = Choices::new(disk.clone());
        fresh.change(&entry, true);
        assert_eq!(
            fresh.merge(disk),
            BTreeSet::from(["other-window".to_owned()])
        );
        entry.builtin = true;
        draft.change(&entry, false);
        assert!(!draft.changed());
        entry.id = "viewer".to_owned();
        draft.change(&entry, false);
        assert!(draft.excluded.contains("viewer"));
        entry.id = "json".to_owned();
        entry.builtin = false;
        assert!(matches(&entry, None, "lister-json"));
    }

    #[test]
    fn plugin_filter_includes_dependencies_and_blocking_reason() {
        let entry = sample();
        assert!(matches(&entry, None, "zip"));
        assert!(matches(&entry, None, "viewer"));
        assert!(matches(&entry, None, "files"));
        assert!(status(&entry).contains("files"));
        assert!(!matches(&entry, None, "sftp"));
    }

    #[test]
    fn only_file_providers_require_a_local_selection() {
        for kind in ["interface", "terminal", "filesystem"] {
            assert!(can_run(kind, false));
        }
        for kind in ["lister", "archive", "content"] {
            assert!(!can_run(kind, false));
            assert!(can_run(kind, true));
        }
    }
}
