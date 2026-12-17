use super::*;
use itinavis_ui_components::ButtonGroup;

/// These use the same commands and guards as the file context menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    NewFolder,
    Copy,
    Paste,
    Rename,
    Delete,
    Preview,
    Search,
}

impl Command {
    const FILES: [Self; 5] = [
        Self::NewFolder,
        Self::Copy,
        Self::Paste,
        Self::Rename,
        Self::Delete,
    ];

    pub(super) fn files() -> impl Iterator<Item = Self> {
        Self::FILES
            .into_iter()
            .filter(|command| command.available())
    }

    pub(super) fn available(self) -> bool {
        match self {
            Self::Preview => PaneCommand::Quick.available(),
            Self::Search => crate::ActivityKind::Search.enabled(),
            Self::Copy | Self::Paste => PaneCommand::Copy.available(),
            Self::Delete => PaneCommand::Delete.available(),
            Self::NewFolder | Self::Rename => true,
        }
    }

    fn info(self) -> (&'static str, &'static str, Asset, &'static str) {
        match self {
            Self::NewFolder => ("browser-mkdir", "files.mkdir", Asset::FolderPlus, "F7"),
            Self::Copy => ("browser-copy", "common.copy", Asset::Copy, "Ctrl+C"),
            Self::Paste => (
                "browser-paste",
                "files.paste",
                Asset::ClipboardPaste,
                "Ctrl+V",
            ),
            Self::Rename => (
                "browser-rename",
                "files.rename",
                Asset::TextCursorInput,
                "F2",
            ),
            Self::Delete => ("browser-delete", "common.delete", Asset::Trash, "F8"),
            Self::Preview => (
                "browser-preview",
                "viewer.quick",
                Asset::PanelRight,
                "Ctrl+Q",
            ),
            Self::Search => ("browser-search", "search.files", Asset::Search, "Ctrl+F"),
        }
    }

    fn enabled(self, pane: &FilePane) -> bool {
        match self {
            Self::NewFolder => pane.can_create(),
            Self::Copy => pane.has_selection(),
            Self::Paste => pane.ready() && pane.writable(),
            Self::Rename => pane.writable() && pane.has_single_selection(),
            Self::Delete => pane.can_move(),
            Self::Preview => {
                pane.ready() && (pane.selected_file_path().is_some() || pane.on_folder())
            }
            Self::Search => pane.ready(),
        }
    }

    fn run(self, pane: &mut FilePane, win: &mut Window, cx: &mut Context<FilePane>) {
        if !self.available() || !self.enabled(pane) {
            return;
        }
        cx.emit(PaneEvent::Activate);
        let event = match self {
            Self::NewFolder => PaneEvent::Command(PaneCommand::Create),
            Self::Copy => PaneEvent::CopyToClipboard,
            Self::Paste => PaneEvent::PasteFiles,
            Self::Rename => PaneEvent::Rename,
            Self::Delete => PaneEvent::Command(PaneCommand::Delete),
            Self::Preview => PaneEvent::Command(PaneCommand::Quick),
            Self::Search => return pane.search_files(win, cx),
        };
        cx.emit(event);
    }

    pub(super) fn button(self, pane: &FilePane, named: bool, cx: &Context<FilePane>) -> Button {
        let (id, key, icon, shortcut) = self.info();
        let title = label(key);
        Button::new(id)
            .ghost()
            .small()
            .icon(icon)
            .when(named, |b| b.label(title.trim_end_matches('…').to_owned()))
            .accessibility_label(title.clone())
            .tooltip(format!("{title}  {}", itinavis::shortcut(shortcut)))
            .disabled(!self.enabled(pane))
            .on_click(cx.listener(move |pane, _, win, cx| self.run(pane, win, cx)))
    }

    pub(super) fn item(self, pane: &FilePane, owner: WeakEntity<FilePane>) -> PopupMenuItem {
        let (_, key, icon, _) = self.info();
        PopupMenuItem::new(label(key))
            .icon(icon)
            .disabled(!self.enabled(pane))
            .on_click(move |_, win, cx| {
                let _ = owner.update(cx, |pane, cx| self.run(pane, win, cx));
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    List,
    Names,
    Tiles(FileLayout),
    Levels,
    Tree,
}

impl View {
    const ALL: [Self; 7] = [
        Self::Tiles(FileLayout::SmallIcons),
        Self::Tiles(FileLayout::LargeIcons),
        Self::List,
        Self::Names,
        Self::Levels,
        Self::Tiles(FileLayout::Gallery),
        Self::Tree,
    ];

    fn visible() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|view| match view {
            Self::Tiles(layout) => layout.available(),
            _ => true,
        })
    }

    fn info(self) -> (&'static str, Asset) {
        match self {
            Self::List | Self::Tiles(FileLayout::List) => ("menu.items.detailed", Asset::List),
            Self::Names => ("menu.items.brief", Asset::LayoutList),
            Self::Tiles(FileLayout::SmallIcons) => ("files.view.small_icons", Asset::Grid3x3),
            Self::Tiles(FileLayout::LargeIcons) => ("files.view.large_icons", Asset::LayoutGrid),
            Self::Tiles(FileLayout::Gallery) => ("files.view.gallery", Asset::GalleryHorizontal),
            Self::Levels => ("navigation.mode.columns", Asset::Columns3),
            Self::Tree => ("navigation.mode.tree", Asset::FolderTree),
        }
    }

    fn selected(pane: &FilePane) -> Self {
        match pane.navigation() {
            Navigation::Tree => Self::Tree,
            Navigation::Columns => Self::Levels,
            Navigation::Panels if pane.brief() => Self::Names,
            Navigation::Panels if pane.layout() == FileLayout::List => Self::List,
            Navigation::Panels => Self::Tiles(pane.layout()),
        }
    }

    fn apply(self, pane: &mut FilePane, cx: &mut Context<FilePane>) {
        if pane.is_computer() {
            return;
        }
        match self {
            Self::List | Self::Names => {
                pane.set_navigation(Navigation::Panels, cx);
                if pane.brief() != (self == Self::Names) || pane.layout() != FileLayout::List {
                    pane.set_brief(self == Self::Names, cx);
                }
            }
            Self::Tiles(layout) => {
                pane.set_navigation(Navigation::Panels, cx);
                pane.set_layout(layout, cx);
            }
            Self::Levels => pane.set_navigation(Navigation::Columns, cx),
            Self::Tree => pane.set_navigation(Navigation::Tree, cx),
        }
        cx.emit(PaneEvent::Activate);
    }
}

impl FilePane {
    pub(super) fn view_switch(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let selected = View::selected(self);
        ButtonGroup::new("browser-views")
            .small()
            .compact()
            .ghost()
            .children(View::visible().map(|view| {
                let (key, icon) = view.info();
                Button::new(key)
                    .icon(icon)
                    .selected(view == selected)
                    .toggled(view == selected)
                    .accessibility_label(label(key))
                    .tooltip(label(key))
                    .on_click(cx.listener(move |pane, _, _, cx| view.apply(pane, cx)))
            }))
    }

    pub(super) fn view_picker(&self, named: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        Button::new("browser-view")
            .small()
            .ghost()
            .icon(View::selected(self).info().1)
            .accessibility_label(label("menu.view"))
            .tooltip(label("menu.view"))
            .when(named, |b| {
                b.label(label("menu.view"))
                    .child(Icon::new(Asset::ChevronDown).size_3())
            })
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                let Some(entity) = owner.upgrade() else {
                    return menu;
                };
                entity.read(cx).view_menu(menu, owner.clone())
            })
    }

    pub(super) fn view_menu(&self, mut menu: PopupMenu, owner: WeakEntity<FilePane>) -> PopupMenu {
        let selected = View::selected(self);
        for view in View::visible() {
            let owner = owner.clone();
            let (key, icon) = view.info();
            menu = menu.item(
                PopupMenuItem::new(label(key))
                    .icon(icon)
                    .checked(selected == view)
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| view.apply(p, cx));
                    }),
            );
        }
        menu.scrollable(true)
    }

    pub(super) fn sort_picker(&self, named: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        Button::new("browser-sort")
            .small()
            .ghost()
            .icon(Asset::ArrowUpDown)
            .accessibility_label(label("files.sort_by"))
            .tooltip(label("files.sort_by"))
            .when(named, |b| {
                b.label(label("files.sort_by"))
                    .child(Icon::new(Asset::ChevronDown).size_3())
            })
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                let Some(entity) = owner.upgrade() else {
                    return menu;
                };
                entity.read(cx).sort_menu(menu, owner.clone())
            })
    }

    pub(super) fn sort_menu(&self, mut menu: PopupMenu, owner: WeakEntity<FilePane>) -> PopupMenu {
        let columns = self.set();
        for field in columns.fields.iter().filter(|f| f.visible) {
            let source = owner.clone();
            let id = field.id.clone();
            let current = columns.sort.first().filter(|s| s.id == id);
            menu = menu.item(
                PopupMenuItem::new(field.title())
                    .when_some(current, |m, s| {
                        m.icon(if s.descending {
                            Asset::ArrowDown
                        } else {
                            Asset::ArrowUp
                        })
                    })
                    .on_click(move |_, _, cx| {
                        let _ = source.update(cx, |p, cx| {
                            if p.set().fields.iter().any(|f| f.id == id && f.visible) {
                                cx.emit(PaneEvent::Activate);
                                p.sort_column(&id, false, cx);
                            }
                        });
                    }),
            );
        }
        menu.scrollable(true)
    }
}
