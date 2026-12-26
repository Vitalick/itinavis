//! An installed plugin describes the tree. Each workspace owns its interaction state.
use super::*;
use itinavis_plugins::{SidebarIcon, SidebarItem, SidebarSection};
use std::collections::BTreeSet;

pub(crate) struct PluginSection {
    owner: Plugin,
    section: &'static SidebarSection,
    key: String,
    pub(super) visible: bool,
    pub(super) pinned: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    collapsed: BTreeSet<&'static str>,
    cursor: usize,
}

#[derive(Clone, Copy)]
struct Row {
    item: &'static SidebarItem,
    depth: usize,
}

impl PluginSection {
    pub(crate) fn registered(cx: &App) -> Vec<Self> {
        itinavis_plugins::registry()
            .sidebar_sections()
            .map(|(owner, section)| Self::new(owner, section, cx))
            .collect()
    }

    fn new(owner: Plugin, section: &'static SidebarSection, cx: &App) -> Self {
        Self {
            owner,
            section,
            key: format!("{}:{}", owner.id(), section.id),
            visible: false,
            pinned: false,
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            collapsed: BTreeSet::new(),
            cursor: 0,
        }
    }

    fn id(&self, part: &str) -> SharedString {
        format!("plugin-{part}-{}", self.key).into()
    }

    fn rows(&self) -> Vec<Row> {
        fn append(
            tree: &PluginSection,
            items: &'static [SidebarItem],
            depth: usize,
            rows: &mut Vec<Row>,
        ) {
            for item in items {
                rows.push(Row { item, depth });
                if !tree.collapsed.contains(item.id.as_str()) {
                    append(tree, &item.children, depth + 1, rows);
                }
            }
        }
        let mut rows = Vec::new();
        append(self, &self.section.items, 0, &mut rows);
        rows
    }

    fn icon(&self) -> Icon {
        use assets::IconName as Glyph;
        Icon::new(match self.section.icon {
            SidebarIcon::Import => Glyph::FileInput,
            SidebarIcon::List => Glyph::List,
            SidebarIcon::Folder => Glyph::Folder,
            SidebarIcon::Database => Glyph::Database,
            SidebarIcon::Terminal => Glyph::Terminal,
            SidebarIcon::Bookmark => Glyph::Bookmark,
        })
    }
}

impl Workspace {
    // Exercise real menu commands without shipping a sample section in the import plugin.
    #[cfg(test)]
    pub(crate) fn add_sidebar_fixture(&mut self, cx: &App) {
        use std::sync::LazyLock;
        static SECTIONS: LazyLock<Vec<SidebarSection>> = LazyLock::new(|| {
            serde_json::from_slice(include_bytes!(
                "../../../../itinavis-plugins/tests/fixtures/sidebar.json"
            ))
            .unwrap()
        });
        if itinavis_plugins::enabled(Plugin::Import) {
            self.plugin_sections.extend(
                SECTIONS
                    .iter()
                    .map(|s| PluginSection::new(Plugin::Import, s, cx)),
            );
        }
    }

    pub(crate) fn pinned_plugin_sections(&self) -> BTreeMap<String, bool> {
        self.plugin_sections
            .iter()
            .filter(|s| s.pinned)
            .map(|s| (s.key.clone(), s.visible))
            .collect()
    }

    pub(crate) fn restore_plugin_sections(&mut self, pinned: &BTreeMap<String, bool>) {
        for s in &mut self.plugin_sections {
            s.pinned = pinned.contains_key(&s.key);
            s.visible = pinned.get(&s.key).copied().unwrap_or_default();
        }
    }

    pub(super) fn visible_plugins(&self) -> impl Iterator<Item = (usize, &PluginSection)> {
        self.plugin_sections
            .iter()
            .enumerate()
            .filter(|(_, s)| self.settings.bars.rail && s.visible)
    }

    fn toggle_plugin_section(&mut self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        let section = &mut self.plugin_sections[index];
        section.visible = !section.visible;
        if section.visible {
            self.server_dialog_return = None;
            win.focus(&section.focus, cx);
        } else {
            self.focus_after_tool_closed(win, cx);
        }
        cx.notify();
    }

    pub(super) fn plugin_rail_button(
        &self,
        index: usize,
        s: &PluginSection,
        win: &Window,
        cx: &Context<Self>,
    ) -> Button {
        rail_button(
            s.id("button"),
            s.section.title(self.settings.language).to_owned(),
            s.icon(),
            s.visible,
            win,
            cx,
        )
        .on_click(cx.listener(move |w, _, win, cx| w.toggle_plugin_section(index, win, cx)))
    }

    fn activate_plugin_item(
        &mut self,
        index: usize,
        row: usize,
        item: &'static SidebarItem,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = &mut self.plugin_sections[index];
        s.cursor = row;
        win.focus(&s.focus, cx);
        cx.notify();
        if !item.children.is_empty() {
            if !s.collapsed.remove(item.id.as_str()) {
                s.collapsed.insert(&item.id);
            }
            return;
        }
        if let Some(menu) = &item.menu {
            // The loader checked this name against the owner's MENU query.
            if let Some(cmd) = crate::menus::Item::ALL
                .iter()
                .find(|cmd| cmd.plugin_action() == menu)
            {
                self.perform(*cmd, win, cx);
                return;
            }
            self.notice = Some(label("plugins.addon_error"));
            return;
        }
        let owner = s.owner;
        cx.spawn(async move |w, cx| {
            if !cx
                .background_executor()
                .spawn(async move { item.invoke(owner) })
                .await
            {
                let _ = w.update(cx, |w, cx| {
                    w.notice = Some(format!(
                        "{} · {}",
                        label("plugins.addon_error"),
                        item.title(w.settings.language)
                    ));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn plugin_section_key(
        &mut self,
        index: usize,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if key.modifiers != Modifiers::default() {
            return;
        }
        let s = &mut self.plugin_sections[index];
        let rows = s.rows();
        let cursor = s.cursor;
        let Row { item, depth } = rows[cursor];
        let group = !item.children.is_empty();
        let expanded = group && !s.collapsed.contains(item.id.as_str());
        let next = match key.key.as_str() {
            "home" => 0,
            "end" => rows.len() - 1,
            "up" => cursor.saturating_sub(1),
            "down" => (cursor + 1).min(rows.len() - 1),
            "left" if !expanded => rows[..cursor]
                .iter()
                .rposition(|r| r.depth < depth)
                .unwrap_or(cursor),
            "right" if expanded => cursor + 1,
            "right" if !group => cursor,
            "left" | "right" | "enter" | "space" => {
                self.activate_plugin_item(index, cursor, item, win, cx);
                win.prevent_default();
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        s.cursor = next;
        s.scroll.scroll_to_item(next);
        win.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn render_plugin_section(
        &self,
        index: usize,
        s: &PluginSection,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let title = s.section.title(self.settings.language).to_owned();
        let pin = label(if s.pinned {
            "plugins.unpin_section"
        } else {
            "plugins.pin_section"
        });
        let hide = label("plugins.hide_section");
        let header = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.clone()),
            )
            .child(
                Button::new(s.id("pin"))
                    .xsmall()
                    .ghost()
                    .icon(assets::IconName::Pin)
                    .selected(s.pinned)
                    .toggled(s.pinned)
                    .tooltip(pin.clone())
                    .accessibility_label(pin)
                    .on_click(cx.listener(move |w, _, win, cx| {
                        let s = &mut w.plugin_sections[index];
                        s.pinned = !s.pinned;
                        win.focus(&s.focus, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new(s.id("hide"))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(hide.clone())
                    .accessibility_label(hide)
                    .on_click(
                        cx.listener(move |w, _, win, cx| w.toggle_plugin_section(index, win, cx)),
                    ),
            );
        let visible = s.rows();
        let branches = selection_tree::branches(visible.iter().map(|r| r.depth));
        let rows = visible.into_iter().zip(branches).enumerate().map(
            |(row, (Row { item, .. }, branch))| {
                let name = item.title(self.settings.language).to_owned();
                let expanded = !s.collapsed.contains(item.id.as_str());
                let kind = if item.children.is_empty() {
                    selection_tree::Item::Command
                } else {
                    selection_tree::Item::Folder { expanded }
                };
                let button = Button::new(s.id(&format!("row-{}", item.id)))
                    .ghost()
                    .xsmall()
                    .h(rems(1.5))
                    .px_0()
                    .tab_stop(false)
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .accessibility_label(name.clone())
                    .tooltip(name.clone())
                    .when(!item.children.is_empty(), |b| b.aria_expanded(expanded))
                    .child(branch.item(kind, name, cx))
                    .on_click(cx.listener(move |w, _, win, cx| {
                        w.activate_plugin_item(index, row, item, win, cx)
                    }));
                selection_tree::row(s.cursor == row, None, cx).child(button)
            },
        );
        div()
            .id(s.id("panel"))
            .test_support()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .p_2()
            .gap_1()
            .text_sm()
            .border_color(cx.theme().border)
            .when(self.server_view.right, |d| d.border_l_1())
            .when(!self.server_view.right, |d| d.border_r_1())
            .when(
                self.servers_visible()
                    || self.server_view.commands_visible
                    || self.plugin_sections[..index]
                        .iter()
                        .any(|other| other.visible),
                |d| d.border_t_1(),
            )
            .child(header)
            .child(
                selection_tree::list(cx)
                    .id(s.id("tree"))
                    .track_focus(&s.focus)
                    .aria_label(title)
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&s.scroll)
                    .capture_key_down(
                        cx.listener(move |w, e, win, cx| w.plugin_section_key(index, e, win, cx)),
                    )
                    .children(rows),
            )
    }
}
