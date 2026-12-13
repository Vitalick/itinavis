//! One set of commands drives the menu, keyboard and customizable bars.
use super::*;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use itinavis_files_ui::PaneCommand;
use serde::{Deserialize, Serialize};
mod bars;
mod dialogs;
pub(crate) use bars::{Bar, Bars};
#[cfg(test)]
mod tests;

macro_rules! items {
    ($($item:ident => ($label:literal,$key:literal)),+ $(,)?) => {
        #[derive(Clone,Copy,Debug,Eq,PartialEq,Serialize,Deserialize)]
        #[serde(rename_all="snake_case")]
    pub(crate) enum Item { $($item),+ }
        impl Item {
            pub(super) const ALL:&[Self]=&[$(Self::$item),+];
            pub(super) fn label(self)->&'static str { match self { $(Self::$item=>$label),+ } }
            fn default_key(self)->&'static str { match self { $(Self::$item=>$key),+ } }
        }
    }
}

items! {
    Rename => ("rename_entry", "F2"),
    View => ("preview", "F3"),
    Edit => ("edit", "F4"),
    Copy => ("copy", "F5"),
    Move => ("move", "F6"),
    Create => ("mkdir", "F7"),
    Delete => ("delete", "F8"),
    Open => ("open", "Enter"),
    Path => ("open_path", "Ctrl+L"),
    Refresh => ("refresh", "Ctrl+R"),
    Transfers => ("operations", "Ctrl+J"),
    Mark => ("menu_mark", "Insert"),
    All => ("menu_all", "Ctrl+A"),
    Invert => ("menu_invert", ""),
    MarkMask => ("mark_mask", ""),
    UnmarkMask => ("unmark_mask", ""),
    Filter => ("filter", "Ctrl+F12"),
    ClearFilter => ("clear_filter", "Ctrl+F10"),
    Search => ("search", "Ctrl+F"),
    Next => ("find_next", "Ctrl+G"),
    Measure => ("measure_or_mark", "Space"),
    Map => ("size_map", "Ctrl+Shift+S"),
    Details => ("scan_details", "Ctrl+Shift+E"),
    Bookmarks => ("bookmarks", "Ctrl+D"),
    Drive => ("drive_choose", "Alt+D"),
    Focus => ("command", "Ctrl+↓"),
    Quick => ("quick_view", "Ctrl+Q"),
    Servers => ("ssh_manager", "Ctrl+N"),
    Sidebar => ("ssh_sidebar", ""),
    Session => ("tab_connect", ""),
    Workspace => ("view_current", "Ctrl+Shift+L"),
    Remember => ("remember_view",""),
    Startup => ("view_startup", "Ctrl+Alt+L"),
    Colors => ("view_colors", "Ctrl+Shift+P"),
    List => ("list_columns", ""),
    Brief => ("menu_brief", ""),
    Hidden => ("show_hidden", ""),
    Brackets => ("brackets", ""),
    ResetTab => ("menu_inherit", ""),
    New => ("tab_new", "Ctrl+T"),
    CloseTab => ("tab_close", "Ctrl+W"),
    Columns => ("columns", "Ctrl+Shift+T"),
    Rows => ("rows", ""),
    Swap => ("pane_swap", "Ctrl+U"),
    Close => ("close", "Ctrl+Shift+W"),
    Settings => ("settings", "Ctrl+,"),
    Bars => ("custom_bars", ""),
    Import => ("import_settings", ""),
    Undo => ("undo_import", ""),
    Theme => ("pref_theme", ""),
    Language => ("language", ""),
    Launch => ("menu_add_command", ""),
    Manage => ("menu_manage", ""),
    Shortcuts => ("menu_keys", "F1"),
    About => ("menu_about", ""),
}
impl From<PaneCommand> for Item {
    fn from(cmd: PaneCommand) -> Self {
        match cmd {
            PaneCommand::View => Self::View,
            PaneCommand::Edit => Self::Edit,
            PaneCommand::Copy => Self::Copy,
            PaneCommand::Move => Self::Move,
            PaneCommand::Create => Self::Create,
            PaneCommand::Delete => Self::Delete,
        }
    }
}
impl Item {
    pub(super) fn for_layout(self, legacy: bool) -> Self {
        match (self, legacy) {
            (Self::New, true) => Self::Columns,
            (Self::CloseTab, true) => Self::Close,
            (Self::Columns, true) => Self::New,
            (Self::Close, true) => Self::CloseTab,
            _ => self,
        }
    }

    fn shortcut(self, legacy: bool) -> &'static str {
        self.for_layout(legacy).default_key()
    }
}

type Menu = (&'static str, &'static str, &'static [Item]);
const MENUS: &[Menu] = &[
    (
        "files",
        "files-menu",
        &[
            Item::Rename,
            Item::View,
            Item::Edit,
            Item::Copy,
            Item::Move,
            Item::Create,
            Item::Delete,
            Item::Open,
            Item::Path,
            Item::Refresh,
            Item::Transfers,
        ],
    ),
    (
        "menu_select",
        "select-menu",
        &[
            Item::Mark,
            Item::All,
            Item::Invert,
            Item::MarkMask,
            Item::UnmarkMask,
            Item::Filter,
            Item::ClearFilter,
        ],
    ),
    (
        "menu_commands",
        "command-menu",
        &[
            Item::Search,
            Item::Next,
            Item::Measure,
            Item::Map,
            Item::Details,
            Item::Bookmarks,
            Item::Drive,
            Item::Focus,
            Item::Quick,
        ],
    ),
    (
        "menu_network",
        "network-menu",
        &[Item::Servers, Item::Sidebar, Item::Session, Item::Transfers],
    ),
    (
        "view",
        "view-menu",
        &[
            Item::Workspace,
            Item::Remember,
            Item::Startup,
            Item::Colors,
            Item::List,
            Item::Brief,
            Item::Hidden,
            Item::Brackets,
            Item::ResetTab,
            Item::New,
            Item::CloseTab,
            Item::Columns,
            Item::Rows,
            Item::Swap,
            Item::Close,
        ],
    ),
    (
        "menu_config",
        "config-menu",
        &[
            Item::Settings,
            Item::Bars,
            Item::Import,
            Item::Undo,
            Item::Theme,
            Item::Language,
        ],
    ),
    ("menu_launch", "launch-menu", &[Item::Launch, Item::Manage]),
    ("menu_help", "help-menu", &[Item::Shortcuts, Item::About]),
];

struct Popup {
    index: usize,
    menu: Entity<PopupMenu>,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    _dismiss: Subscription,
}

#[derive(Copy, Clone, Default, PartialEq, Eq)]
pub(super) struct TabOptions {
    hidden: Option<bool>,
    brackets: Option<bool>,
}

#[derive(Default)]
pub(super) struct MenuState {
    alt: bool,
    popup: Option<Popup>,
}

impl Workspace {
    fn checked(&self, cmd: Item, cx: &App) -> bool {
        let options = self.tab_options(self.active);
        match cmd {
            Item::Hidden => options.show_hidden,
            Item::Brackets => options.brackets,
            Item::Brief => self.active_pane(cx).brief(),
            Item::Sidebar => self.servers_visible(),
            Item::Quick => self
                .preview
                .as_ref()
                .is_some_and(|p| p.source == self.active),
            Item::Map => self.active_pane(cx).map_open(),
            _ => false,
        }
    }

    fn reason(&self, cmd: Item, cx: &App) -> Option<&'static str> {
        use Item::*;
        let slot = &self.files[&self.active];
        let p = slot.pane.read(cx);
        let file_actions = matches!(
            cmd,
            Open | Rename
                | View
                | Edit
                | Copy
                | Move
                | Create
                | Delete
                | Path
                | Refresh
                | Mark
                | All
                | Invert
                | MarkMask
                | UnmarkMask
                | Filter
                | ClearFilter
                | Search
                | Next
                | Measure
                | Map
                | Details
                | Bookmarks
                | Drive
                | Quick
                | List
                | Brief
                | Brackets
                | Hidden
        );
        if file_actions && (slot.terminal_tab || self.expanded) {
            return Some("needs_pane");
        }
        match cmd {
            Rename if !p.has_single_selection() => Some("needs_single"),
            View | Edit if p.selected_file_path().is_none() => Some("needs_file"),
            Edit if p.folder().source.is_remote() => Some("needs_local"),
            Copy | Move | Delete if !p.has_selection() || !p.ready() => Some("needs_selection"),
            Create if !p.can_create() => Some("needs_dir"),
            Mark | Measure if p.current().is_none() || !p.ready() => Some("needs_selection"),
            Quick if self.preview.is_none() && p.on_parent() => Some("needs_selection"),
            Manage if self.settings.bars.commands.is_empty() => Some("no_commands"),
            Close
                if self.groups[&self.group(self.active)]
                    .tabs
                    .iter()
                    .any(|id| self.files[id].pinned) =>
            {
                Some("unpin_first")
            }
            CloseTab if slot.pinned => Some("unpin_first"),
            Close | CloseTab
                if self.files.len() == 1 && slot.session.is_none() && slot.shell.is_none() =>
            {
                Some("needs_another")
            }
            Swap if self.groups.len() < 2 => Some("needs_another"),
            ResetTab
                if slot.temporary_options == Default::default()
                    && p.columns() == &self.settings.columns_for(self.group(self.active)) =>
            {
                Some("already_default")
            }
            Undo if self.settings.imported.restore.is_none() => Some("no_import"),
            Servers | Session if self.connecting => Some("connecting"),
            Focus if !self.settings.command && !p.folder().source.is_remote() => {
                Some("needs_command")
            }
            _ => None,
        }
    }

    pub(super) fn tab_options(&self, id: usize) -> itinavis_files_ui::PaneOptions {
        let mut options = self.settings.pane_options(self.group(id));
        let local = self.files[&id].temporary_options;
        if let Some(hidden) = local.hidden {
            options.show_hidden = hidden;
        }
        if let Some(brackets) = local.brackets {
            options.brackets = brackets;
        }
        options
    }

    pub(super) fn perform(&mut self, cmd: Item, win: &mut Window, cx: &mut Context<Self>) {
        use Item::*;
        if let Some(reason) = self.reason(cmd, cx) {
            self.notice = Some(label(reason));
            cx.notify();
            return;
        }
        match cmd {
            Rename => self.path_dialog(PathAction::Rename, win, cx),
            View => self.view_file(cx),
            Edit => self.edit_file(cx),
            Copy => self.copy_file(win, cx),
            Move | Delete => self.confirm_file(cmd == Delete, win, cx),
            Create => self.path_dialog(PathAction::Create, win, cx),
            Open => self.update_pane(cx, FilePane::open),
            Path => self.path_dialog(PathAction::Open, win, cx),
            Refresh => self.update_pane(cx, FilePane::reload),
            Transfers => self.toggle_transfers(cx),
            Mark => self.update_pane(cx, |p, cx| {
                p.mark(cx);
                p.step(1, cx)
            }),
            All => self.update_pane(cx, FilePane::mark_all),
            Invert => self.update_pane(cx, FilePane::invert_marks),
            MarkMask | UnmarkMask => self.mask_dialog(cmd, win, cx),
            Filter => self.update_pane(cx, |p, cx| p.filter_dialog(win, cx)),
            ClearFilter => self.update_pane(cx, FilePane::clear_filter),
            Search => self.search_dialog(win, cx),
            Next => self.update_pane(cx, FilePane::find_next),
            Measure => self.update_pane(cx, FilePane::measure),
            Map => self.update_pane(cx, FilePane::toggle_map),
            Details => self.update_pane(cx, |p, cx| p.scan_details(win, cx)),
            Bookmarks => self.bookmark_dialog(win, cx),
            Drive => self.open_drives(None, win, cx),
            Focus => self.focus_command(win, cx),
            Quick => self.toggle_preview(cx),
            Servers => self.connect_dialog(win, cx),
            Sidebar => self.toggle_servers(win, cx),
            Session => self.connect_at(Some(self.active), win, cx),
            Workspace => self.environment_dialog(view::Purpose::Current, win, cx),
            Remember => self.environment_dialog(view::Purpose::Remember, win, cx),
            Startup => self.environment_dialog(view::Purpose::Startup, win, cx),
            Colors => self.colors_dialog(win, cx),
            List => self.update_pane(cx, |p, cx| p.edit_columns(win, cx)),
            Brief => self.update_pane(cx, FilePane::toggle_brief),
            Hidden | Brackets | ResetTab => {
                let current = self.tab_options(self.active);
                let local = &mut self.files.get_mut(&self.active).unwrap().temporary_options;
                match cmd {
                    Hidden => local.hidden = Some(!current.show_hidden),
                    Brackets => local.brackets = Some(!current.brackets),
                    _ => *local = Default::default(),
                }
                let options = self.tab_options(self.active);
                self.update_pane(cx, |p, cx| {
                    p.set_options(options, cx);
                    if cmd == ResetTab {
                        p.set_columns(self.settings.columns_for(self.group(self.active)), cx);
                    }
                });
                cx.notify();
            }
            New => self.create_tab(self.active, None, win, cx),
            CloseTab => self.close_tab(self.active, win, cx),
            Columns => self.split(SplitAxis::Columns, win, cx),
            Rows => self.split(SplitAxis::Rows, win, cx),
            Swap => self.swap_panes(cx),
            Close => self.close_active(win, cx),
            Settings => self.preferences(win, cx),
            Bars => self.customize(win, cx),
            Import => self.import_dialog(win, cx),
            Undo => self.undo_import_dialog(win, cx),
            Theme => {
                self.settings.appearance = self.settings.appearance.next();
                self.settings.appearance.apply(win, cx);
                self.save_settings(cx);
            }
            Language => {
                self.settings.language = if self.settings.language == "en" {
                    "ru"
                } else {
                    "en"
                };
                gpui_kit::component::set_locale(self.settings.language);
                self.save_settings(cx);
            }
            Launch | Manage => self.launch_dialog((cmd == Manage).then_some(0), win, cx),
            Shortcuts | About => self.help_dialog(cmd, win, cx),
        }
    }

    fn close_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.menus.popup.take() {
            if let Some(focus) = open.previous
                && open.focus.contains_focused(win, cx)
            {
                focus.focus(win, cx);
            }
            cx.notify();
        }
    }

    fn open_menu(&mut self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        let previous = self
            .menus
            .popup
            .take()
            .and_then(|v| v.previous)
            .or_else(|| win.focused(cx));
        let (key, _, items) = MENUS[index];
        let owner = cx.weak_entity();
        let popup = PopupMenu::build(win, cx, |mut menu, _, cx| {
            menu = menu.accessibility_label(label(key)).scrollable(true);
            if let Some(f) = &previous {
                menu = menu.action_context(f.clone());
            }
            for &cmd in items {
                let owner = owner.clone();
                let key = cmd.shortcut(self.settings.legacy_pane_keys);
                let mut caption = label(cmd.label());
                if !key.is_empty() {
                    caption.push_str(&format!("    {key}"));
                }
                let why = self.reason(cmd, cx);
                if let Some(reason) = why {
                    caption.push_str(&format!(" · {}", label(reason)));
                }
                menu = menu.item(
                    PopupMenuItem::new(caption)
                        .checked(self.checked(cmd, cx))
                        .disabled(why.is_some())
                        .on_click(move |_, win, cx| {
                            let _ = owner.update(cx, |w, cx| {
                                w.close_menu(win, cx);
                                w.perform(cmd, win, cx);
                            });
                        }),
                );
            }
            if key == "menu_launch" {
                for action in &self.settings.bars.commands {
                    let owner = owner.clone();
                    let action = action.clone();
                    menu = menu.item(
                        PopupMenuItem::new(action.name.clone())
                            .disabled(self.active_pane(cx).folder().source.is_remote())
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |w, cx| {
                                    w.close_menu(win, cx);
                                    w.confirm_run(action.clone(), win, cx);
                                });
                            }),
                    );
                }
            }
            menu
        });
        let dismiss = cx.subscribe_in(&popup, win, |w, menu, _: &DismissEvent, win, cx| {
            if w.menus.popup.as_ref().is_some_and(|p| p.menu == *menu) {
                w.close_menu(win, cx);
            }
        });
        let focus = popup.focus_handle(cx);
        focus.focus(win, cx);
        self.menus.popup = Some(Popup {
            index,
            menu: popup,
            focus,
            previous,
            _dismiss: dismiss,
        });
        cx.notify();
    }

    pub(super) fn menu_keys(&mut self, e: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key != "alt" {
            self.menus.alt = false;
        }
        if win.has_active_dialog(cx) {
            return;
        }
        if let Some(menu) = &self.menus.popup {
            let i = menu.index;
            match e.keystroke.key.as_str() {
                "left" => self.open_menu((i + MENUS.len() - 1) % MENUS.len(), win, cx),
                "right" => self.open_menu((i + 1) % MENUS.len(), win, cx),
                "escape" | "f10" => self.close_menu(win, cx),
                _ => return,
            }
            win.prevent_default();
            cx.stop_propagation();
        }
    }

    pub(super) fn alt_menu(
        &mut self,
        e: &ModifiersChangedEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let only_alt = e.modifiers
            == Modifiers {
                alt: true,
                ..Default::default()
            };
        if !win.has_active_dialog(cx) && e.modifiers == Modifiers::default() && self.menus.alt {
            if self.menus.popup.is_some() {
                self.close_menu(win, cx);
            } else {
                self.open_menu(0, win, cx);
            }
        }
        self.menus.alt = only_alt;
    }

    pub(super) fn first_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.open_menu(0, win, cx);
    }

    pub(super) fn menu_bar(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let narrow = win.viewport_size().width < win.rem_size() * 58.;
        div()
            .id("main-menu")
            .role(Role::MenuBar)
            .flex()
            .items_center()
            .h_7()
            .flex_shrink_0()
            .px_1()
            .bg(cx.theme().sidebar)
            .children(MENUS.iter().enumerate().map(|(i, &(caption, id, _))| {
                let open = self.menus.popup.as_ref().filter(|m| m.index == i);
                div()
                    .id(("menu-tab", i))
                    .relative()
                    .child(
                        Button::new(id)
                            .ghost()
                            .compact()
                            .small()
                            .when(narrow, |b| b.xsmall())
                            .label(label(caption))
                            .open(open.is_some())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |w, _, win, cx| {
                                    win.prevent_default();
                                    cx.stop_propagation();
                                    if w.menus.popup.as_ref().is_some_and(|m| m.index == i) {
                                        w.close_menu(win, cx);
                                    } else {
                                        w.open_menu(i, win, cx);
                                    }
                                }),
                            ),
                    )
                    .on_hover(cx.listener(move |w, hover: &bool, win, cx| {
                        if *hover && w.menus.popup.as_ref().is_some_and(|m| m.index != i) {
                            w.open_menu(i, win, cx);
                        }
                    }))
                    .when_some(open, |d, m| {
                        d.child(deferred(
                            anchored()
                                .anchor(Anchor::TopLeft)
                                .snap_to_window_with_margin(px(6.))
                                .child(div().size_full().occlude().child(m.menu.clone())),
                        ))
                    })
            }))
            .into_any_element()
    }
}
