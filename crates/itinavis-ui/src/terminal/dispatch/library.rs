//! Saved commands, their previews, and explicit run and draft actions.
use super::*;
use gpui_kit::component::Selectable as _;
use itinavis_ui_components::Textarea;
mod catalog;
mod clipboard;
mod editor;
mod groups;
#[cfg(test)]
mod interaction_tests;
mod management;
mod menu;
mod movement;
mod pinned;
mod preview;
mod rename;
mod run;
mod selection;
mod sequence;
use run::SavedAction;
mod store;
mod tree;
use crate::sidebar_tree;
use std::collections::BTreeSet;
use store::{Command, Entries, PARAMETER};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct CommandKey {
    name: String,
    imported: bool,
}

impl CommandKey {
    fn caption(&self, name: &str) -> String {
        if self.imported {
            format!("TOML · {name}")
        } else {
            name.to_owned()
        }
    }
}

pub(crate) struct Library {
    owner: WeakEntity<Workspace>,
    path: Option<PathBuf>,
    saved: Entries,
    pinned: Vec<String>,
    imported: Entries,
    filter: Entity<InputState>,
    selected: Option<CommandKey>,
    marked: BTreeSet<String>,
    range_start: Option<String>,
    show_checks: bool,
    list_focus: FocusHandle,
    preview: Entity<TextareaState>,
    show_preview: bool,
    scroll: UniformListScrollHandle,
    collapsed: BTreeSet<CommandKey>,
    clipboard: Option<clipboard::Clipboard>,
    insertion: Option<(String, sidebar_tree::DropPosition)>,
    rename: Option<rename::Rename>,
    pending_rename: Option<Task<()>>,
    busy: bool,
    status: Option<&'static str>,
}

impl Workspace {
    pub(crate) fn ensure_library(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.command_library.is_none() {
            let owner = cx.weak_entity();
            self.command_library = Some(cx.new(|cx| Library::new(owner, win, cx)));
        }
    }

    pub(crate) fn focus_command_filter(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = false;
        self.server_view.commands_visible = true;
        self.ensure_library(win, cx);
        if let Some(library) = &self.command_library {
            library.update(cx, |library, cx| {
                library.pending_rename = None;
                library.filter.update(cx, |field, cx| {
                    field.focus(win, cx);
                    field.select_all(win, cx);
                });
                cx.notify();
            });
        }
    }

    pub(crate) fn toggle_library(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = false;
        self.server_view.commands_visible = !self.server_view.commands_visible;
        if self.server_view.commands_visible {
            self.ensure_library(win, cx);
            if let Some(view) = &self.command_library {
                // A floating sidebar can close on focus loss without calling toggle_library.
                view.update(cx, |library, cx| {
                    library.back_to_list(cx);
                    win.focus(&library.filter.focus_handle(cx), cx);
                });
            }
        } else {
            if let Some(view) = &self.command_library {
                view.update(cx, Library::back_to_list);
            }
            self.focus_after_tool_closed(win, cx);
        }
        cx.notify();
    }

    fn command_insert_target<'a>(&'a self, cx: &'a App) -> Option<&'a Entity<TextareaState>> {
        if !self.settings.command || self.files.is_empty() {
            return None;
        }
        let input = if let Some(dispatch) = self.visible_dispatch(cx) {
            let form = dispatch.read(cx);
            if form.active != self.active || form.direct || form.sending() || !form.valid_draft(cx)
            {
                return None;
            }
            &form.input
        } else {
            self.file_draft(cx)?
        };
        (!input.read(cx).is_composing()).then_some(input)
    }

    fn insert_command(&mut self, text: &str, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.command_insert_target(cx).cloned() else {
            return false;
        };
        input.update(cx, |input, cx| {
            input.replace(text.to_owned(), win, cx);
            input.focus(win, cx);
        });
        if let Some(dispatch) = self.visible_dispatch(cx) {
            dispatch.update(cx, |form, cx| {
                form.picker = false;
                cx.notify();
            });
        }
        true
    }
}

impl Dispatch {
    fn valid_draft(&self, cx: &App) -> bool {
        self.targets
            .iter()
            .find(|r| Some(r.id) == self.current)
            .is_none_or(|r| {
                r.shell
                    .upgrade()
                    .is_some_and(|s| s.read(cx).epoch == r.epoch && !s.read(cx).locked())
            })
    }
}

fn expand(body: &str, value: &str) -> Option<String> {
    let count = body.matches(PARAMETER).count();
    if count == 0 {
        return Some(body.to_owned());
    }
    if value.is_empty()
        || value.contains(char::is_control)
        || body.len() - count * PARAMETER.len() + count.checked_mul(value.len())? > 65536
    {
        return None;
    }
    Some(body.replace(PARAMETER, value))
}

impl Library {
    fn new(owner: WeakEntity<Workspace>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(win, cx).placeholder(label("snippet.search")));
        cx.subscribe(&filter, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.scroll = UniformListScrollHandle::new();
                s.reveal_selection(cx);
                cx.notify();
            }
        })
        .detach();
        let preview = cx.new(|cx| TextareaState::new(win, cx).soft_wrap(false));
        Self::reload(cx);
        Self {
            owner,
            path: None,
            filter,
            saved: Entries::new(),
            pinned: Vec::new(),
            imported: Entries::new(),
            selected: None,
            marked: BTreeSet::new(),
            range_start: None,
            show_checks: false,
            list_focus: cx.focus_handle(),
            preview,
            scroll: UniformListScrollHandle::new(),
            collapsed: BTreeSet::new(),
            clipboard: None,
            insertion: None,
            rename: None,
            pending_rename: None,
            busy: true,
            status: None,
            show_preview: false,
        }
    }

    fn reload(cx: &mut Context<Self>) {
        let path = settings::config_file("terminal-commands.json");
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let path = path?;
                    store::load(&path).map(|entries| {
                        let pinned = Self::load_pinned(&path);
                        (path, entries, pinned)
                    })
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match loaded {
                    Ok((path, saved, pinned)) => {
                        s.scroll = UniformListScrollHandle::new();
                        s.selected = None;
                        s.status = None;
                        s.path = Some(path);
                        s.saved = saved;
                        s.clear_marks();
                        s.pinned = pinned;
                        s.notify_toolbar(cx);
                    }
                    Err(_) => {
                        s.path = None;
                        s.status = Some("snippet.error");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn back_to_list(&mut self, cx: &mut Context<Self>) {
        self.pending_rename = None;
        self.rename = None;
        self.selected = None;
        if self.path.is_some() {
            self.status = None;
        }
        cx.notify();
    }

    fn selection(&self) -> Option<(&CommandKey, &Command)> {
        let key = self.selected.as_ref()?;
        let map = if key.imported {
            &self.imported
        } else {
            &self.saved
        };
        Some((key, map.get(&key.name)?))
    }

    fn choose(&mut self, key: CommandKey, win: &mut Window, cx: &mut Context<Self>) {
        if self.selected.as_ref() == Some(&key) {
            return;
        }
        self.show_preview = false;
        self.selected = Some(key);
        let Some((_, command)) = self.selection() else {
            self.reveal_selection(cx);
            cx.notify();
            return;
        };
        self.preview
            .update(cx, |s, cx| s.set_value(command.body().to_owned(), win, cx));
        self.reveal_selection(cx);
        self.status = None;
        cx.notify();
    }

    fn import(&mut self, _: &ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("legacy.pick").into()),
        });
        self.busy = true;
        cx.notify();
        cx.spawn_in(win, async move |owner, cx| {
            let result = if let Ok(Ok(Some(files))) = chosen.await
                && let Some(file) = files.into_iter().next()
            {
                Some(
                    cx.background_spawn(async move { store::legacy(&file) })
                        .await,
                )
            } else {
                None
            };
            let _ = owner.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Some(Ok(list)) => {
                        s.imported = list;
                        s.selected = None;
                        s.scroll = UniformListScrollHandle::new();
                        s.status = Some("snippet.imported")
                    }
                    Some(Err(_)) => s.status = Some("snippet.invalid"),
                    _ => {}
                }
                cx.notify()
            });
        })
        .detach();
    }
}

impl Render for Library {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.owner.upgrade();
        let narrow = owner
            .as_ref()
            .is_some_and(|w| w.read(cx).narrow_sidebar(win));
        let pinned = owner
            .as_ref()
            .is_some_and(|w| w.read(cx).server_view.commands_pinned);
        let pin_label = label(if pinned {
            "snippet.unpin"
        } else {
            "snippet.pin"
        });
        let pin = self.owner.clone();
        let close = self.owner.clone();
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .p_2()
            .gap_1()
            .text_sm()
            .child(
                div()
                    .id("library-heading")
                    .test_support()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label(if narrow {
                                "snippet.library_short"
                            } else {
                                "snippet.library"
                            })),
                    )
                    .child(self.list_actions(cx))
                    .child(self.more_actions(cx))
                    .child(
                        Button::new("pin-library")
                            .xsmall()
                            .ghost()
                            .icon(crate::assets::IconName::Pin)
                            .selected(pinned)
                            .toggled(pinned)
                            .tooltip(pin_label.clone())
                            .accessibility_label(pin_label)
                            .on_click(move |_, win, cx| {
                                let _ = pin.update(cx, |w, cx| {
                                    w.server_view.commands_pinned = !w.server_view.commands_pinned;
                                    win.focus(&w.server_focus, cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Button::new("close-library")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .accessibility_label(label("common.dismiss"))
                            .on_click(move |_, win, cx| {
                                let _ = close.update(cx, |w, cx| w.toggle_library(win, cx));
                            }),
                    ),
            )
            .capture_key_down(cx.listener(Self::library_key))
            .child(
                self.command_list(
                    narrow,
                    owner
                        .as_ref()
                        .is_some_and(|w| w.read(cx).compact_selection(win)),
                    cx,
                ),
            )
            .when_some(self.status, |d, k| d.child(div().text_xs().child(label(k))))
    }
}

impl Library {
    /// Compare XML records with the same validated file used for the final merge.
    pub(crate) fn saved_command_bodies(
        path: &std::path::Path,
    ) -> std::io::Result<std::collections::BTreeMap<String, String>> {
        Ok(store::load(path)?
            .commands
            .into_iter()
            .map(|(name, command)| (name, command.body().to_owned()))
            .collect())
    }

    pub(crate) fn valid_import_command(name: &str, body: &str) -> bool {
        store::valid(name, body)
    }

    pub(crate) fn import_commands(
        path: &std::path::Path,
        commands: &[(String, String)],
        save_settings: impl FnOnce() -> std::io::Result<()>,
        owner: &Entity<Workspace>,
        cx: &mut App,
    ) -> std::io::Result<()> {
        let saved = store::import_commands(path, commands, save_settings)?;
        let windows = Workspace::workspaces(cx)
            .filter(|window| window != owner)
            .chain(std::iter::once(owner.clone()))
            .collect::<Vec<_>>();
        for window in windows {
            if let Some(library) = window.read(cx).command_library.clone() {
                library.update(cx, |library, cx| {
                    if library.path.as_deref() == Some(path) {
                        library.saved.clone_from(&saved);
                        cx.notify();
                    }
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::expand;
    #[test]
    fn placeholders_are_literal_single_pass_and_bounded() {
        assert_eq!(
            expand("echo {{value}}", "$HOME {{value}}").unwrap(),
            "echo $HOME {{value}}"
        );
        assert!(expand("echo {{value}}", "").is_none());
        assert!(expand("echo {{value}}", "a\nb").is_none());
        assert!(expand(&"{{value}}".repeat(4096), "0123456789abcdefgh").is_none());
    }
}
