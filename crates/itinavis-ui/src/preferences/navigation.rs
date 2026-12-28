use super::*;

impl Preferences {
    fn toggle_branch(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    pub(super) fn settings_navigation(
        &mut self,
        pages: Vec<(&'static str, Section, Vec<Field>)>,
        query: &str,
        plugin_pages: &[&'static itinavis_plugins::Entry],
        compact_navigation: bool,
        cx: &Context<Self>,
    ) -> (Stateful<Div>, Vec<Field>) {
        let mut nav = div()
            .id("settings-navigation")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .px_1()
            .overflow_y_scroll()
            .track_scroll(&self.navigation_scroll)
            .when(compact_navigation, |d| d.gap_0());

        let mut last_group = None;
        let mut group_index = 0;
        let mut count = 0;
        let mut rows = Vec::new();
        let searching = !query.is_empty();
        let chevron = |open| {
            if open {
                assets::IconName::ChevronDown
            } else {
                assets::IconName::ChevronRight
            }
        };
        for (group, section, fields) in pages {
            let is_plugins = section == Section::Plugins;
            let open = if searching {
                !is_plugins || !self.plugins.search_collapsed
            } else {
                !self.collapsed.contains(group)
            };
            if is_plugins {
                group_index = count;
            } else if last_group != Some(group) {
                last_group = Some(group);
                group_index = count;
                nav = nav.child(
                    Button::new(group)
                        .ghost()
                        .flex_shrink_0()
                        .small()
                        .when(compact_navigation, |b| b.xsmall())
                        .w_full()
                        .justify_start()
                        .font_weight(FontWeight::BOLD)
                        .icon(chevron(open))
                        .accessibility_label(label(group))
                        .tooltip(label(group))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .text_left()
                                .truncate()
                                .child(label(group)),
                        )
                        .on_click(cx.listener(move |form, _, _, cx| {
                            if !searching {
                                form.toggle_branch(group, cx);
                            }
                        })),
                );
                count += 1;
            }
            if section == self.section {
                rows = fields;
                if self.reveal_section && (is_plugins || open) {
                    self.navigation_scroll.scroll_to_top_of_item(group_index);
                    self.reveal_section = false;
                }
            }
            if !is_plugins && !open {
                continue;
            }
            let button = self.settings_section_button(section, compact_navigation, cx);
            let row = div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .when(is_plugins && !plugin_pages.is_empty(), |row| {
                    row.child(
                        Button::new("settings-toggle-plugins")
                            .ghost()
                            .xsmall()
                            .icon(chevron(open))
                            .toggled(open)
                            .accessibility_label(label("plugins.options"))
                            .on_click(cx.listener(move |form, _, _, cx| {
                                if searching {
                                    form.plugins.search_collapsed = open;
                                    cx.notify();
                                } else {
                                    form.toggle_branch(group, cx);
                                }
                            })),
                    )
                })
                .child(button);
            nav = nav.child(row);
            count += 1;
            if is_plugins && open {
                for &entry in plugin_pages {
                    let id = entry.id.as_str();
                    let active = self.plugins.detail.is_some_and(|detail| detail.id == id);
                    if active && self.reveal_plugin {
                        self.navigation_scroll
                            .scroll_to_top_of_item(count.saturating_sub(1));
                        self.reveal_plugin = false;
                    }
                    nav = nav.child(self.plugin_navigation_button(
                        entry,
                        active,
                        compact_navigation,
                        cx,
                    ));
                    count += 1;
                }
            }
        }
        (nav, rows)
    }

    // Keep each button's builder chain in its own stack frame. Together they
    // can overflow the Windows main thread in unoptimized builds.
    fn settings_section_button(
        &self,
        section: Section,
        compact_navigation: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_plugins = section == Section::Plugins;
        let selected = section == self.section && self.plugins.detail.is_none();
        Button::new(section.key())
            .flex_shrink_0()
            .flex_1()
            .min_w_0()
            .justify_start()
            .small()
            .when(compact_navigation, |b| b.xsmall())
            .ghost()
            .when(!is_plugins, |b| b.pl_4())
            .icon(section.icon())
            .when(selected, |b| b.font_weight(FontWeight::SEMIBOLD))
            .when(is_plugins, |b| b.font_weight(FontWeight::BOLD))
            .tooltip(label(section.key()))
            .accessibility_label(label(section.key()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_left()
                    .truncate()
                    .child(label(section.key())),
            )
            .selected(selected)
            .toggled(selected)
            .on_click(cx.listener(move |form, _, _, cx| {
                form.plugins.detail = None;
                form.section = section;
                cx.notify();
            }))
            .into_any_element()
    }

    fn plugin_navigation_button(
        &self,
        entry: &'static itinavis_plugins::Entry,
        active: bool,
        compact_navigation: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = entry.id.as_str();
        let name = entry.name(self.draft.language);
        Button::new(SharedString::from(format!("settings-plugin-{id}")))
            .flex_shrink_0()
            .w_full()
            .justify_start()
            .pl_8()
            .small()
            .when(compact_navigation, |b| b.xsmall())
            .ghost()
            .selected(active)
            .toggled(active)
            .accessibility_label(name)
            .tooltip(name)
            .child(div().min_w_0().flex_1().text_left().truncate().child(name))
            .on_click(cx.listener(move |form, _, _, cx| {
                form.select_plugin(entry);
                cx.notify();
            }))
            .into_any_element()
    }
}
