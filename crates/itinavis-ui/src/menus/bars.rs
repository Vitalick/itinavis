use super::*;
use itinavis_ui_components::DropdownMenu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bar {
    Top,
    Side,
    Bottom,
}

impl Bar {
    pub(super) fn caption(self, title: &str) -> &str {
        if self == Self::Bottom {
            title
                .strip_suffix('…')
                .or_else(|| title.strip_suffix("..."))
                .unwrap_or(title)
                .trim_end()
        } else {
            title
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Launcher {
    pub name: String,
    pub command: String,
}

// Store only the identity and visibility. Captions, shortcuts, availability
// and the actual launcher command always come from their current definitions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MenuAction {
    Builtin(Item),
    Launcher { name: String, occurrence: usize },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuRow {
    action: MenuAction,
    #[serde(default)]
    pub hidden: bool,
}

impl MenuRow {
    pub(super) fn item(&self) -> Option<Item> {
        match self.action {
            MenuAction::Builtin(item) => Some(item),
            MenuAction::Launcher { .. } => None,
        }
    }

    pub(super) fn launcher<'a>(&self, bars: &'a Bars) -> Option<&'a Launcher> {
        let MenuAction::Launcher { name, occurrence } = &self.action else {
            return None;
        };
        bars.commands
            .iter()
            .filter(|cmd| &cmd.name == name)
            .nth(*occurrence)
    }

    pub(crate) fn title(&self) -> String {
        match &self.action {
            MenuAction::Builtin(item) => item.menu_title(),
            MenuAction::Launcher { name, .. } => name.clone(),
        }
    }

    pub(crate) fn shortcut(&self, legacy: bool) -> &'static str {
        self.item().map_or("", |item| item.shortcut(legacy))
    }

    pub(crate) fn required(&self) -> bool {
        matches!(self.item(), Some(Item::Settings | Item::Plugins))
    }

    fn visible(&self) -> bool {
        !self.hidden && self.item().unwrap_or(Item::Launch).available()
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Bars {
    pub top: bool,
    pub vertical: bool,
    pub rail: bool,
    pub commands: Vec<Launcher>,
    #[serde(deserialize_with = "read_top_items")]
    top_items: Vec<Item>,
    side_items: Vec<Item>,
    bottom_items: Vec<Item>,
    #[serde(
        default,
        deserialize_with = "read_menus",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    menus: BTreeMap<String, Vec<MenuRow>>,
}

// Move only actions that actually belonged to the old menu. Do this at
// deserialization so a later reset cannot revive old hidden flags.
fn read_menus<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> Result<BTreeMap<String, Vec<MenuRow>>, D::Error> {
    use Item::*;
    let mut menus = BTreeMap::<String, Vec<MenuRow>>::deserialize(de)?;
    let mut moved = Vec::new();
    for (old, rows) in &mut menus {
        rows.retain(|row| {
            let target = match (old.as_str(), row.item()) {
                (
                    "files-menu",
                    Some(
                        Rename | View | Edit | Copy | Move | Create | Delete | CopyTo | MoveTo
                        | Synchronize | Transfers,
                    ),
                ) => "actions-menu",
                ("files-menu", Some(Refresh)) | ("command-menu", Some(Quick)) => "view-menu",
                ("files-menu", Some(LinkFolders)) => "window-menu",
                ("select-menu", Some(Filter | ClearFilter))
                | ("command-menu", Some(Search | QuickFind | Next)) => "search-menu",
                ("command-menu", Some(Bookmarks | Computer | Drive))
                | ("view-menu", Some(New | NewWindow | CloseTab)) => "files-menu",
                ("command-menu", Some(Stream)) => "network-menu",
                (
                    "command-menu",
                    Some(
                        Measure | Map | Details | Sqlite | Focus | LocalShell | SendCommand
                        | TerminalLock | LockAll,
                    ),
                )
                | ("view-menu", Some(Colors))
                | ("launch-menu", Some(Launch | Manage) | None) => "tools-menu",
                (
                    "view-menu",
                    Some(
                        Workspace | Remember | Startup | Detach | OpenWorkspace | SaveWorkspace
                        | Columns | Rows | Swap | Close,
                    ),
                ) => "window-menu",
                _ => return true,
            };
            moved.push((target, row.clone()));
            false
        });
    }
    menus.remove("command-menu");
    menus.remove("launch-menu");
    for (target, row) in moved {
        menus.entry(target.to_owned()).or_default().push(row);
    }
    Ok(menus)
}

fn read_top_items<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<Item>, D::Error> {
    use Item::*;
    let mut saved = Vec::<Item>::deserialize(de)?;
    if saved
        == [
            Columns, Rows, Close, Quick, Servers, Search, Language, Theme, Settings, Transfers,
        ]
    {
        return Ok(self::Bars::default().top_items);
    }
    // Migrate the former fixed cluster, including on customized bars.
    // Users can still explicitly add the two selectors back.
    if saved.ends_with(&[Language, Theme, Settings, Transfers]) {
        saved.truncate(saved.len() - 4);
    }
    if saved == [Quick, Servers, Search] {
        saved.clear();
    }
    saved.retain(|item| !matches!(item, Search | Settings | Transfers));
    Ok(saved)
}

impl Default for Bars {
    fn default() -> Self {
        use Item::*;
        Self {
            top: true,
            vertical: false,
            rail: true,
            commands: Vec::new(),
            top_items: Vec::new(),
            side_items: vec![Swap, Copy, Move, Create, Delete],
            bottom_items: vec![Rename, View, Edit, Copy, Move, Create, Delete],
            menus: BTreeMap::new(),
        }
    }
}

impl Bars {
    pub(crate) fn default_menu(&self, index: usize) -> Vec<MenuRow> {
        let layout = &MENUS[index];
        let mut rows: Vec<_> = layout
            .items()
            .map(|item| MenuRow {
                action: MenuAction::Builtin(item),
                hidden: false,
            })
            .collect();
        if layout.has_launchers() {
            let mut seen = BTreeMap::new();
            for command in &self.commands {
                let count = seen.entry(&command.name).or_insert(0);
                rows.push(MenuRow {
                    action: MenuAction::Launcher {
                        name: command.name.clone(),
                        occurrence: *count,
                    },
                    hidden: false,
                });
                *count += 1;
            }
        }
        rows
    }

    pub(crate) fn menu(&self, index: usize) -> Vec<MenuRow> {
        let mut available = self.default_menu(index);
        let Some(saved) = self.menus.get(MENUS[index].id) else {
            return available;
        };
        // Whitelist the entries from this menu, drop duplicates and removed
        // launchers and append commands introduced since the layout was saved.
        let mut ordered = Vec::with_capacity(available.len());
        for row in saved {
            if let Some(i) = available.iter().position(|v| v.action == row.action) {
                let mut entry = available.remove(i);
                entry.hidden = row.hidden && !entry.required();
                ordered.push(entry);
            }
        }
        ordered.extend(available);
        ordered
    }

    pub(crate) fn set_menu(&mut self, index: usize, rows: Vec<MenuRow>) {
        let id = MENUS[index].id;
        if rows == self.default_menu(index) {
            self.menus.remove(id);
        } else {
            self.menus.insert(id.to_owned(), rows);
        }
    }

    pub(super) fn visible_menu(&self, index: usize) -> Vec<MenuRow> {
        let mut rows = self.menu(index);
        rows.retain(MenuRow::visible);
        rows
    }

    pub(super) fn has_menu(&self, index: usize) -> bool {
        let layout = &MENUS[index];
        if layout.has_launchers() && layout.addons().next().is_some() {
            return true;
        }
        if self.menus.contains_key(layout.id) {
            self.menu(index).iter().any(MenuRow::visible)
        } else {
            layout.items().any(Item::available)
        }
    }

    pub(crate) fn entries(&self, which: Bar) -> &[Item] {
        match which {
            Bar::Top => &self.top_items,
            Bar::Side => &self.side_items,
            Bar::Bottom => &self.bottom_items,
        }
    }
    pub(crate) fn edit(&mut self, which: Bar, item: Item, step: Option<isize>) {
        let entries = match which {
            Bar::Top => &mut self.top_items,
            Bar::Side => &mut self.side_items,
            Bar::Bottom => &mut self.bottom_items,
        };
        if let Some(ix) = entries.iter().position(|v| *v == item) {
            if let Some(step) = step {
                let to = ix.saturating_add_signed(step).min(entries.len() - 1);
                entries.swap(ix, to);
            } else {
                entries.remove(ix);
            }
        } else if step.is_none() {
            entries.push(item);
        }
    }
}

// Measure once per toolbar, with the same font, gaps and padding as its buttons.
// Reserve the direction indicator even when no destination is currently selected.
fn caption_width(win: &Window, text: &str, size: Pixels, weight: FontWeight) -> Pixels {
    let mut run = win.text_style().to_run(text.len());
    run.font.weight = weight;
    win.text_system()
        .shape_line(text.to_owned().into(), size, &[run], None)
        .width
        .ceil()
}

fn footer_width(win: &Window, item: Item, title: &str, font: Pixels) -> Pixels {
    let arrow = if matches!(item, Item::Copy | Item::Move) {
        font * 1.1 + win.rem_size() * 0.25
    } else {
        px(0.)
    };
    caption_width(win, title, font, FontWeight::NORMAL) + arrow
}

#[derive(Clone, Copy)]
struct ToolSize {
    narrow: bool,
    font: Pixels,
    gap: Pixels,
}

impl ToolSize {
    fn for_bar(bar: Bar, tools: &[(Item, String)], legacy: bool, win: &Window) -> Self {
        let rem = win.rem_size();
        let width = win.viewport_size().width;
        let font = rem * 0.875;
        if bar != Bar::Bottom {
            return Self {
                narrow: width < rem * 55.,
                font,
                gap: rem * 0.25,
            };
        }
        let count = tools.len().max(1) as f32;
        let gap = rem * if width / count < rem * 6. { 0.25 } else { 0.5 };
        let slot = (width - gap * (count + 1.)) / count;
        let available = (slot - gap - px(4.)).max(px(0.));
        let mut widest = px(1.);
        let mut narrow = false;
        for (item, title) in tools {
            let action = footer_width(win, *item, bar.caption(title), font);
            widest = widest.max(action);
            let key = item.shortcut(legacy);
            if !narrow && !key.is_empty() {
                let key_width = caption_width(
                    win,
                    &itinavis::shortcut(key),
                    rem * 0.75,
                    FontWeight::MEDIUM,
                );
                let badge = (key_width + rem * 0.5 + px(2.)).max(rem * 1.65);
                narrow = action + badge + rem * 0.25 > available;
            }
        }
        // Drop the badges before reducing the type. All names share one size.
        let font = (font * (available / widest).min(1.)).max(rem * 0.6875);
        Self {
            narrow: narrow || widest > available,
            font,
            gap,
        }
    }
}

impl Workspace {
    pub(crate) fn has_toolbar(&self, bar: Bar) -> bool {
        self.settings
            .bars
            .entries(bar)
            .iter()
            .copied()
            .any(Item::available)
    }

    pub(crate) fn divider_toolbar(&self) -> bool {
        self.settings.bars.vertical
            && self.has_toolbar(Bar::Side)
            && !self.solo
            // Only a single, full-height divider can host the tools.
            && matches!(
                &self.layout,
                Layout::Split { axis: SplitAxis::Columns, children }
                    if matches!(children.as_ref(), [Layout::Pane(_), Layout::Pane(_)])
            )
    }

    pub(crate) fn pane_tools_menu(
        &mut self,
        id: tabs::TabId,
        mut menu: PopupMenu,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        if !self.settings.bars.vertical || self.divider_toolbar() || !self.has_toolbar(Bar::Side) {
            return menu;
        }
        // Compute availability and dispatch against the same visible tab.
        self.activate(id, cx);
        menu = menu.separator();
        for &item in self.settings.bars.entries(Bar::Side) {
            if !item.available() {
                continue;
            }
            let owner = cx.weak_entity();
            menu = menu.item(
                itinavis_files_ui::menu_item(
                    item.menu_title(),
                    item.shortcut(self.settings.legacy_pane_keys),
                    self.reason(item, cx).map(label),
                )
                .checked(self.checked(item, cx))
                .on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        if w.active == id && w.files.contains_key(&id) {
                            w.perform(item, win, cx);
                        }
                    });
                }),
            );
        }
        menu
    }

    fn tool(
        &self,
        bar: Bar,
        item: Item,
        title: &str,
        size: ToolSize,
        cx: &Context<Self>,
    ) -> AnyElement {
        use Item::*;
        let key = item.shortcut(self.settings.legacy_pane_keys);
        let narrow = size.narrow;
        let title = bar.caption(title);
        let id = match (bar, item) {
            (Bar::Top, Servers) => "ssh",
            (Bar::Top, Quick) => "quick-preview",
            (Bar::Top, Theme) => "theme",
            _ => item.label(),
        };
        let reason = self.reason(item, cx);
        let direction = matches!(item, Copy | Move)
            .then(|| self.transfer_direction(cx))
            .flatten();
        // A hidden shortcut stays discoverable on hover and by screen reader.
        let mut tip = (bar != Bar::Bottom || (narrow && !key.is_empty())).then(|| title.to_owned());
        if let Some(text) = &mut tip {
            if !key.is_empty() {
                text.push_str(&format!("  {}", itinavis::shortcut(key)));
            }
            if item == Search {
                text.push_str(&format!(" · {}", itinavis::shortcut("Alt+F7")));
            }
        }
        let detail = reason.map(label).or_else(|| {
            let arrow = direction?;
            if arrow == "⇆" {
                return Some(label("transfer.copy.choose_folder"));
            }
            let target = self.destination(cx)?;
            Some(format!("{arrow}  {}", self.describe(target, cx)))
        });
        if let Some(detail) = detail {
            if let Some(text) = &mut tip {
                text.push_str(" · ");
                text.push_str(&detail);
            } else {
                tip = Some(detail);
            }
        }
        if item == Theme && bar != Bar::Bottom {
            use settings::Appearance as Mode;
            let current = self.settings.appearance;
            let owner = cx.weak_entity();
            let button = Button::new(id)
                .ghost()
                .small()
                .compact()
                .accessibility_label(label("settings.theme"))
                .tooltip(label(current.key()));
            let button = match current {
                Mode::System => button.icon(assets::IconName::Monitor),
                Mode::Light => button.icon(IconName::Sun),
                Mode::Dark => button.icon(IconName::Moon),
            };
            return button
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                    for mode in [Mode::System, Mode::Light, Mode::Dark] {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label(mode.key()))
                                .checked(mode == current)
                                .on_click(move |_, win, cx| {
                                    let _ = owner.update(cx, |w, cx| {
                                        w.settings.appearance = mode;
                                        mode.apply(win, cx);
                                        w.save_settings(cx);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                })
                .into_any_element();
        }
        if item == Language && bar != Bar::Bottom {
            let owner = cx.weak_entity();
            let current = self.settings.language;
            return Button::new(id)
                .ghost()
                .small()
                .compact()
                .icon(IconName::Globe)
                .accessibility_label(title.to_owned())
                .when_some(tip, |b, tip| b.tooltip(tip))
                .when(bar == Bar::Top, |b| b.label(current.to_uppercase()))
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                    for (code, name) in [("ru", "Русский"), ("en", "English")] {
                        let owner = owner.clone();
                        menu =
                            menu.item(PopupMenuItem::new(name).checked(code == current).on_click(
                                move |_, _, cx| {
                                    let _ = owner.update(cx, |w, cx| {
                                        w.settings.language = code;
                                        gpui_kit::component::set_locale(code);
                                        w.save_settings(cx);
                                        cx.refresh_windows();
                                    });
                                },
                            ));
                    }
                    menu
                })
                .into_any_element();
        }
        let mut button = Button::new(id)
            .when(bar != Bar::Bottom, |b| b.ghost())
            .small()
            .compact()
            .accessibility_label(title.to_owned())
            .when_some(tip, |b, tip| b.tooltip(tip))
            .disabled(reason.is_some())
            .selected(self.checked(item, cx));
        if bar == Bar::Bottom {
            let disabled = reason.is_some();
            let theme = cx.theme();
            let key_bg = if disabled {
                theme
                    .muted
                    .opacity(if theme.is_dark() { 0.52 } else { 0.76 })
            } else {
                theme
                    .button_active
                    .opacity(if theme.is_dark() { 0.68 } else { 0.38 })
            };
            let ink = if disabled {
                theme
                    .muted_foreground
                    .opacity(if theme.is_dark() { 0.77 } else { 0.91 })
            } else {
                theme.foreground.blend(theme.muted_foreground.opacity(0.50))
            };
            button = button
                .w_full()
                .h_8()
                .px(size.gap * 0.5)
                .when(disabled, |b| {
                    b.bg(theme.muted.opacity(0.56))
                        .border_color(theme.border.opacity(0.38))
                        .text_color(ink)
                })
                .when(!narrow && !key.is_empty(), |b| {
                    b.child(
                        div()
                            .id(SharedString::from(format!("footer-shortcut-{key}")))
                            .test_support()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .min_w(rems(1.65))
                            .h(rems(1.32))
                            .px_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(theme.border.opacity(if disabled { 0.38 } else { 0.58 }))
                            .bg(key_bg)
                            .text_color(ink)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child(itinavis::shortcut(key)),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("footer-title-{id}")))
                        .test_support()
                        .text_size(size.font)
                        .whitespace_nowrap()
                        .flex_shrink_0()
                        .font_weight(FontWeight::NORMAL)
                        .child(title.to_owned()),
                )
                .when_some(direction.filter(|_| !disabled), |b, arrow| {
                    b.child(div().text_size(size.font).flex_shrink_0().child(arrow))
                });
        } else {
            button = match item {
                Columns => button
                    .icon(IconName::PanelLeft)
                    .when(!narrow && bar == Bar::Top, |b| b.label(label("pane.split"))),
                Rows => button.icon(IconName::PanelBottom),
                Close | CloseTab => button.icon(IconName::Close),
                View | Quick => button
                    .icon(IconName::Eye)
                    .when(!narrow && bar == Bar::Top, |b| {
                        b.label(label("common.preview"))
                    }),
                Theme => button.icon(if cx.theme().is_dark() {
                    IconName::Moon
                } else {
                    IconName::Sun
                }),
                Settings => button.icon(assets::IconName::Settings),
                Servers => button
                    .icon(assets::IconName::Network)
                    .when(!narrow && bar == Bar::Top, |b| {
                        b.label(label("ssh.sidebar.servers"))
                    }),
                Search => button
                    .icon(IconName::Search)
                    .when(!narrow && bar == Bar::Top, |b| b.label(title.to_owned())),
                Refresh => button.icon(IconName::RefreshCw),
                Focus => button.icon(assets::IconName::SquareTerminal),
                New => button.icon(assets::IconName::Plus),
                Copy => button.icon(assets::IconName::Copy),
                Swap => button.icon(assets::IconName::ArrowLeftRight),
                Move => button.icon(assets::IconName::Move),
                Create => button.icon(assets::IconName::FolderPlus),
                Delete => button.icon(assets::IconName::Trash),
                Drive => button.icon(assets::IconName::HardDrive),
                Design => button.icon(assets::IconName::PanelsTopLeft),
                _ if bar == Bar::Side => button.label(title.chars().take(2).collect::<String>()),
                _ => button.label(title.to_owned()),
            };
        }
        if bar == Bar::Side
            && matches!(item, Copy | Move)
            && let Some(direction) = direction
        {
            button = button.xsmall().label(direction);
        }
        if item == Design && reason.is_none() {
            return button
                .dropdown_menu_with_anchor(Anchor::TopLeft, self.design_choices(None, cx))
                .into_any_element();
        }
        button
            .on_click(cx.listener(move |w, _, win, cx| w.perform(item, win, cx)))
            .into_any_element()
    }

    pub(crate) fn toolbar(&self, bar: Bar, window: &Window, cx: &Context<Self>) -> AnyElement {
        let side = bar == Bar::Side;
        let items = self
            .settings
            .bars
            .entries(bar)
            .iter()
            .copied()
            .filter(|item| item.available())
            .map(|item| {
                let title = if item == Item::Focus && self.command_available(self.active, cx) {
                    label("menu.items.cmdline")
                } else {
                    label(item.label())
                };
                (item, title)
            })
            .collect::<Vec<_>>();
        let size = ToolSize::for_bar(bar, &items, self.settings.legacy_pane_keys, window);
        let id = match bar {
            Bar::Top => "toolbar",
            Bar::Side => "side-tools",
            Bar::Bottom => "function-keys",
        };
        div()
            .id(id)
            .test_support()
            .role(Role::Toolbar)
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(size.gap)
            .border_color(cx.theme().border)
            .when(side, |d| {
                d.flex_col().w_10().py_2().border_r_1().overflow_y_scroll()
            })
            .when(!side, |d| d.px_2().overflow_x_scroll())
            .when(bar == Bar::Top, |d| {
                d.h_9().border_b_1().bg(cx.theme().list_head.opacity(0.7))
            })
            .when(bar == Bar::Bottom, |d| {
                d.py_2()
                    .px(size.gap)
                    .border_t_1()
                    .bg(cx.theme().sidebar.opacity(0.72))
            })
            .children(items.into_iter().map(|(item, title)| {
                div()
                    .when(bar == Bar::Bottom, |d| {
                        let mut min = window.rem_size() * 2.5;
                        if size.font <= window.rem_size() * 0.6875 {
                            // Very long custom commands may borrow room from shorter neighbors.
                            min = min.max(
                                footer_width(window, item, bar.caption(&title), size.font)
                                    + size.gap
                                    + px(2.),
                            );
                        }
                        d.flex_1().min_w(min)
                    })
                    .when(bar != Bar::Bottom, |d| d.flex_shrink_0())
                    .when(item == Item::Language && bar == Bar::Top, |d| d.ml_auto())
                    .child(self.tool(bar, item, &title, size, cx))
            }))
            .into_any_element()
    }
}
