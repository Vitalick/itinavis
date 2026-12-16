//! The menu bar, editor and shortcut list share one definition. Headings and
//! separators belong to the presentation, never to the saved command list.
use super::{Item, MenuRow};
use Item::*;

struct Section(Option<&'static str>, &'static [Item]);

pub(crate) struct Menu {
    pub title: &'static str,
    pub id: &'static str,
    sections: &'static [Section],
}

impl Menu {
    pub fn items(&self) -> impl Iterator<Item = Item> {
        self.sections.iter().flat_map(|s| s.1.iter().copied())
    }

    pub fn has_launchers(&self) -> bool {
        self.id == "tools-menu"
    }

    pub(super) fn addons(&self) -> impl Iterator<Item = &'static itinavis_plugins::Addon> {
        let addons = if self.has_launchers() {
            itinavis_plugins::registry().addons()
        } else {
            &[]
        };
        addons.iter().filter(|addon| addon.can_launch())
    }

    pub fn group(&self, row: &MenuRow) -> usize {
        // User commands form the final section of Tools.
        row.item()
            .and_then(|item| self.sections.iter().position(|s| s.1.contains(&item)))
            .unwrap_or(self.sections.len())
    }

    pub fn heading(&self, group: usize) -> Option<&'static str> {
        self.sections.get(group).and_then(|s| s.0)
    }
}

pub(crate) const MENUS: &[Menu] = &[
    Menu {
        title: "menu_file",
        id: "files-menu",
        sections: &[
            Section(None, &[New, NewWindow, NewFile]),
            Section(None, &[Open, Path, ExternalEditor]),
            Section(None, &[Bookmarks, Computer, Drive]),
            Section(None, &[Properties, Versions]),
            Section(None, &[CloseTab, CloseWindow]),
        ],
    },
    Menu {
        title: "menu_actions",
        id: "actions-menu",
        sections: &[
            Section(None, &[Rename, View, Edit]),
            Section(None, &[Copy, Move, Create, Delete]),
            Section(None, &[Batch, CopyTo, MoveTo]),
            Section(None, &[Synchronize, Transfers]),
        ],
    },
    Menu {
        title: "menu_select",
        id: "select-menu",
        sections: &[
            Section(None, &[Mark, MarkRange, All, Invert]),
            Section(None, &[MarkMask, UnmarkMask]),
        ],
    },
    Menu {
        title: "menu_search",
        id: "search-menu",
        sections: &[
            Section(None, &[Search, QuickFind, Next]),
            Section(None, &[Filter, ClearFilter]),
        ],
    },
    Menu {
        title: "menu_network",
        id: "network-menu",
        sections: &[
            Section(None, &[Servers, QuickConnect, Session]),
            Section(None, &[ImportXml]),
            Section(None, &[Stream]),
            Section(None, &[Transfers]),
        ],
    },
    Menu {
        title: "pref_tools",
        id: "tools-menu",
        sections: &[
            Section(Some("menu_analysis"), &[Measure, Map, Details, Sqlite]),
            Section(
                Some("pref_terminal"),
                &[LocalShell, Focus, SendCommand, Colors],
            ),
            Section(None, &[TerminalLock, LockAll]),
            Section(Some("menu_launch"), &[Launch, Manage]),
        ],
    },
    Menu {
        title: "view",
        id: "view-menu",
        sections: &[
            Section(None, &[Design]),
            Section(
                None,
                &[Brief, Detailed, SmallIcons, LargeIcons, Gallery, List],
            ),
            Section(None, &[Branch, Hidden, Brackets]),
            Section(None, &[Quick, Refresh]),
            Section(None, &[ResetTab]),
        ],
    },
    Menu {
        title: "menu_window",
        id: "window-menu",
        sections: &[
            Section(Some("menu_tabs"), &[Reopen, Detach]),
            Section(
                Some("menu_panes"),
                &[Columns, Rows, Swap, LinkFolders, Close],
            ),
            Section(
                Some("menu_workspace"),
                &[OpenWorkspace, SaveWorkspace, Workspace, Remember, Startup],
            ),
        ],
    },
    Menu {
        title: "menu_config",
        id: "config-menu",
        sections: &[
            Section(None, &[Settings, Appearance, Language, Bars]),
            Section(None, &[Import, Undo]),
        ],
    },
    Menu {
        title: "menu_help",
        id: "help-menu",
        sections: &[
            Section(None, &[Handbook, Shortcuts]),
            Section(None, &[Diagnostics, Plugins, About]),
        ],
    },
];
