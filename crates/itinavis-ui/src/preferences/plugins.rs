//! Both plugin pages use the same draft, error area and Apply/Cancel
//! actions as the rest of the preferences dialog.
mod options;

use super::*;
use crate::{
    controls::Checkbox,
    plugin_settings::{self, Draft},
};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tooltip::Tooltip;
use itinavis_plugins::{Entry, registry};
use itinavis_ui_components::DropdownMenu;

pub(super) struct Plugins {
    filter: Entity<InputState>,
    scroll: ScrollHandle,
    draft: Option<Draft>,
    inputs: BTreeMap<(&'static str, &'static str), Entity<InputState>>,
    detail: Option<&'static str>,
    error: Option<String>,
}

impl Plugins {
    pub(super) fn snapshot(&mut self, cx: &App) -> Result<plugin_settings::State, String> {
        self.read_inputs(cx)?;
        self.draft
            .as_ref()
            .map(Draft::snapshot)
            .ok_or_else(|| label("plugins.state.read_error"))
    }

    pub(super) fn import(
        &mut self,
        state: plugin_settings::State,
        installed: &std::collections::BTreeSet<String>,
        win: &mut Window,
        cx: &mut Context<Preferences>,
    ) -> Result<usize, String> {
        let mut draft = self
            .draft
            .clone()
            .ok_or_else(|| label("plugins.state.read_error"))?;
        let missing = draft.import(state, installed, registry().entries())?;
        self.load(draft, win, cx);
        Ok(missing)
    }

    pub(super) fn new(win: &mut Window, cx: &mut Context<Preferences>) -> Self {
        let filter = cx.new(|cx| InputState::new(win, cx).placeholder(label("plugins.filter")));
        cx.subscribe(&filter, |form, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                form.plugins.scroll.set_offset(Default::default());
                cx.notify();
            }
        })
        .detach();

        let read = cx.background_spawn(async { Draft::read() });
        cx.spawn_in(win, async move |form, cx| {
            let result = read.await;
            let _ = form.update_in(cx, |form, win, cx| {
                match result {
                    Ok(draft) => form.plugins.load(draft, win, cx),
                    Err(error) => {
                        form.plugins.error =
                            Some(format!("{} · {error}", label("plugins.state.read_error")));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            filter,
            scroll: ScrollHandle::default(),
            draft: None,
            inputs: BTreeMap::new(),
            detail: None,
            error: None,
        }
    }

    pub(super) fn clear_detail(&mut self) {
        self.detail = None;
    }

    pub(super) fn reset_search(&mut self) {
        self.clear_detail();
        self.scroll.set_offset(Default::default());
    }

    pub(super) fn can_reset(&self) -> bool {
        self.ready()
            && registry()
                .entries()
                .iter()
                .any(|entry| Some(entry.id.as_str()) == self.detail && configurable(entry))
    }

    pub(super) fn ready(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn save(
        &mut self,
        save_app: impl FnOnce() -> std::io::Result<()>,
        cx: &App,
    ) -> Result<(), String> {
        self.read_inputs(cx)?;
        if let Some(draft) = &mut self.draft {
            draft.save_with(save_app)
        } else {
            save_app().map_err(|error| format!("{} · {error}", label("settings.error")))
        }
    }

    pub(super) fn localize(&self, win: &mut Window, cx: &mut App) {
        self.filter.update(cx, |input, cx| {
            input.set_placeholder(label("plugins.filter"), win, cx);
            input.set_value("", win, cx);
        });
    }
}

fn configurable(entry: &Entry) -> bool {
    entry.enabled && !entry.settings().is_empty()
}

impl Section {
    pub(super) fn visible(self) -> bool {
        match self {
            Self::Import => crate::menus::Item::Import.available(),
            Self::PluginOptions => !registry().entries().is_empty(),
            _ => true,
        }
    }

    pub(super) fn plugin_page(self) -> bool {
        matches!(self, Self::Plugins | Self::PluginOptions)
    }

    pub(super) fn contains_plugin(self, lang: &str, query: &str) -> bool {
        registry()
            .entries()
            .iter()
            .any(|entry| plugin_settings::matches(entry, lang, query))
    }
}

fn sorted<'a>(entries: impl Iterator<Item = &'a Entry>, lang: &str, group: bool) -> Vec<&'a Entry> {
    let mut entries: Vec<_> = entries.collect();
    entries.sort_by_cached_key(|e| {
        let title = e.name(lang).to_lowercase();
        let title = if lang == "ru" {
            title.replace('ё', "е")
        } else {
            title
        };
        (group && !e.builtin, title, &e.id)
    });
    entries
}

impl Preferences {
    pub(super) fn language(&self, _cx: &App) -> &'static str {
        self.draft.language
    }

    pub(super) fn plugin_navigation(
        &self,
        query: &str,
        cx: &App,
    ) -> Vec<(&'static str, &'static str, bool)> {
        let lang = self.language(cx);
        sorted(
            registry()
                .entries()
                .iter()
                .filter(|entry| plugin_settings::matches(entry, lang, query)),
            lang,
            false,
        )
        .into_iter()
        .map(|entry| {
            (
                entry.id.as_str(),
                entry.name(lang),
                self.plugins.detail == Some(entry.id.as_str()),
            )
        })
        .collect()
    }

    pub(super) fn select_plugin(&mut self, id: &'static str) {
        self.section = Section::PluginOptions;
        self.plugins.detail = Some(id);
        self.collapsed.remove("plugins.status");
        self.collapsed.remove("settings.sections.extensions");
    }

    fn open_plugin_folder(&mut self, cx: &mut Context<Self>) {
        let path = &registry().directory;
        self.error = None;
        if !path.is_absolute() {
            self.error = Some(label("plugins.state.directory_error"));
        } else if let Err(error) = std::fs::create_dir_all(path) {
            self.error = Some(format!(
                "{} · {error}",
                label("plugins.state.directory_error")
            ));
        } else {
            cx.open_with_system(path);
        }
        cx.notify();
    }

    pub(super) fn plugin_page(
        &mut self,
        query: &str,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings = self.section == Section::PluginOptions;
        let lang = self.language(cx);
        let filter = self.plugins.filter.read(cx).value().trim().to_lowercase();
        let mut visible = sorted(
            registry().entries().iter().filter(|entry| {
                (settings || plugin_settings::matches(entry, lang, &filter))
                    && plugin_settings::matches(entry, lang, query)
            }),
            lang,
            !settings,
        );

        let mut page = div()
            .id(if settings {
                "plugin-options-page"
            } else {
                "plugins-page"
            })
            .test_support()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2();
        if settings {
            let selected = visible
                .iter()
                .copied()
                .find(|entry| Some(entry.id.as_str()) == self.plugins.detail)
                .or_else(|| visible.iter().copied().find(|e| configurable(e)))
                .or_else(|| visible.first().copied());
            let id = selected.map(|entry| entry.id.as_str());
            if self.plugins.detail != id {
                self.plugins.detail = id;
                cx.notify();
            }
            if let Some(selected) = selected {
                let owner = cx.weak_entity();
                let options = visible.clone();
                visible.retain(|entry| entry.id == selected.id);
                page = page.child(
                    Button::new("plugin-chooser")
                        .small()
                        .w_full()
                        .label(selected.name(lang).to_owned())
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for entry in &options {
                                let owner = owner.clone();
                                let id = entry.id.as_str();
                                menu = menu.item(
                                    PopupMenuItem::new(entry.name(lang).to_owned())
                                        .checked(id == selected.id)
                                        .on_click(move |_, _, cx| {
                                            let _ = owner.update(cx, |p, cx| {
                                                p.select_plugin(id);
                                                p.reveal_plugin = true;
                                                cx.notify();
                                            });
                                        }),
                                );
                            }
                            menu.scrollable(true)
                        }),
                );
            }
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("plugins-back")
                            .small()
                            .label(label("plugins.back"))
                            .on_click(cx.listener(|form, _, _, cx| {
                                form.section = Section::Plugins;
                                form.plugins.clear_detail();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("plugins.apply_hint")),
                    ),
            );
        } else {
            let folder = registry().directory.display().to_string();
            page = page
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.plugins.filter)
                                    .id("plugins-filter")
                                    .prefix(IconName::Search)
                                    .aria_label(label("plugins.filter"))
                                    .cleanable(true)
                                    .small(),
                            ),
                        )
                        .child(
                            Button::new("plugins-directory")
                                .small()
                                .icon(assets::IconName::FolderOpen)
                                .label(label("plugins.folder"))
                                .tooltip(format!("{folder}\n{}", label("plugins.trust")))
                                .on_click(
                                    cx.listener(|form, _, _, cx| form.open_plugin_folder(cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("plugins.restart")),
                );
        }
        if let Some(error) = self.plugins.error.clone() {
            page = page.child(div().text_sm().text_color(cx.theme().danger).child(error));
        }
        let mut rows = div().flex().flex_col().pr_2().when(!compact, |d| d.pr_3());
        if visible.is_empty() {
            rows = rows.child(
                div()
                    .p_3()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("editor.search.no_matches")),
            );
        }
        let mut builtins = None;
        for entry in visible {
            if settings {
                let mut detail = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .bg(cx.theme().group_box)
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().table_row_border)
                    .p_2()
                    .child(self.plugin_row(entry, lang, compact, cx));
                if configurable(entry) {
                    if let Some(draft) = &self.plugins.draft {
                        detail = detail.child(self.plugin_options(entry, draft, lang, cx));
                    }
                } else if entry.native_plugin() == Some(itinavis_plugins::Plugin::Import)
                    && Section::Import.visible()
                {
                    detail = detail
                        .children(self.import_page(cx).into_iter().map(|field| field.element));
                } else {
                    detail = detail.child(
                        div()
                            .px_2()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("plugins.no_options")),
                    );
                }
                rows = rows.child(detail);
            } else {
                if builtins != Some(entry.builtin) {
                    let group = if entry.builtin {
                        "plugins.builtins"
                    } else {
                        "plugins.external"
                    };
                    rows = rows.child(
                        div()
                            .id(group)
                            .test_support()
                            .flex_shrink_0()
                            .when(builtins.is_some(), |d| d.mt_3())
                            .px_2()
                            .py_1()
                            .bg(cx.theme().muted)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label(group)),
                    );
                    builtins = Some(entry.builtin);
                }
                rows = rows.child(self.plugin_row(entry, lang, compact, cx));
            }
        }
        if settings {
            page.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .id(SharedString::from(format!(
                        "plugin-option-scroll-{}",
                        self.plugins.detail.unwrap_or_default()
                    )))
                    .child(rows),
            )
            .into_any_element()
        } else {
            // Return from a plugin's settings to the same viewport and filter.
            page.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("plugins-list")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.plugins.scroll)
                            .child(rows),
                    )
                    .vertical_scrollbar(&self.plugins.scroll),
            )
            .into_any_element()
        }
    }

    fn plugin_row(
        &self,
        entry: &'static Entry,
        lang: &'static str,
        compact: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let id = entry.id.as_str();
        let checked = self
            .plugins
            .draft
            .as_ref()
            .map_or(entry.enabled, |d| d.checked(entry));
        let color = match entry.status {
            "ready" if !entry.builtin => theme.success,
            "ready" | "disabled" => theme.muted_foreground,
            "dependency" => theme.warning,
            _ => theme.danger,
        };
        let name = entry.name(lang);
        let mut title = id.to_owned();
        if let Some(plugin) = entry.native_plugin() {
            title.push_str(&format!(" · {}", plugin.library_name()));
        }
        if entry.version != 0 {
            title.push_str(&format!(" · v{}", entry.version));
        }
        let types = plugin_settings::types(entry);
        let mut heading = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_x_3()
            .child(
                div()
                    .id(SharedString::from(format!("plugin-name-{id}")))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name)
                    .tooltip(move |win, cx| Tooltip::new(title.clone()).build(win, cx)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(types),
            );
        // Wrap dependency groups independently in narrow windows. On a
        // wide screen they share the heading and keep the list scannable.
        for (key, ids) in [
            ("plugins.state.required", &entry.requires),
            ("plugins.state.optional", &entry.optional),
        ] {
            if !ids.is_empty() {
                heading = heading.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("{} · {}", label(key), ids.join(", "))),
                );
            }
        }
        let mut info = div().min_w_0().flex_1().flex().flex_col().child(heading);
        let description = entry.description(lang);
        if !description.is_empty() {
            info = info.child(div().text_color(theme.muted_foreground).child(description));
        }
        let mut controls = div()
            .max_w(relative(0.35))
            .flex()
            .items_center()
            .justify_end()
            .flex_wrap()
            .gap_1()
            .child(
                div()
                    .id(SharedString::from(format!("plugin-status-{id}")))
                    .text_right()
                    .text_color(color)
                    .child(plugin_settings::status(entry)),
            );
        if self.section == Section::Plugins {
            controls = controls.child(
                Button::new(SharedString::from(format!("plugin-configure-{id}")))
                    .icon(assets::IconName::Settings)
                    .small()
                    .when(!compact, |b| b.label(label("plugins.options")))
                    .accessibility_label(format!("{} · {name}", label("plugins.options")))
                    .tooltip(label("plugins.options"))
                    .on_click(cx.listener(move |form, _, _, cx| {
                        form.select_plugin(id);
                        form.reveal_plugin = true;
                        cx.notify();
                    })),
            );
        }
        div()
            .id(SharedString::from(format!("plugin-row-{id}")))
            .test_support()
            .flex()
            .flex_shrink_0()
            .items_start()
            .gap_2()
            .px_2()
            .py_1p5()
            .when(compact, |d| d.py_1())
            .text_sm()
            .border_b_1()
            .border_color(theme.border.opacity(0.7))
            .child(
                Checkbox::new(SharedString::from(format!("plugin-check-{id}")))
                    .checked(checked)
                    .disabled(!entry.configurable() || !self.plugins.ready())
                    .accessibility_label(format!("{} · {name}", label("plugins.load")))
                    .on_change(cx.listener(move |form, checked, _, cx| {
                        if let Some(draft) = &mut form.plugins.draft {
                            draft.toggle(entry, *checked);
                            cx.notify();
                        }
                    })),
            )
            .child(info)
            .child(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, registry, sorted};

    #[test]
    fn management_groups_builtins_before_external_and_orders_each_by_name() {
        for (_, lang) in crate::settings::LANGUAGES {
            let result = sorted(registry().entries().iter().rev(), lang, true);
            assert!(result.first().unwrap().builtin);
            assert!(!result.last().unwrap().builtin);
            for pair in result.windows(2) {
                let key = |entry: &Entry| {
                    (
                        !entry.builtin,
                        entry.name(lang).to_lowercase().replace('ё', "е"),
                    )
                };
                assert!(key(pair[0]) <= key(pair[1]));
            }
        }
    }
}
