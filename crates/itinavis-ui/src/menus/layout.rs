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
    // Keep saved menu IDs and per-group edits independent of their placement.
    pub(super) fn parent(&self) -> Option<&'static str> {
        match self.id {
            "network-menu" => Some("files-menu"),
            "select-menu" | "search-menu" => Some("actions-menu"),
            "config-menu" => Some("view-menu"),
            _ => None,
        }
    }

    pub(super) fn submenus(&self) -> impl Iterator<Item = usize> {
        MENUS
            .iter()
            .enumerate()
            .filter_map(|(index, menu)| (menu.parent() == Some(self.id)).then_some(index))
    }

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
        title: "menu.file",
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
        title: "menu.edit",
        id: "actions-menu",
        sections: &[
            Section(None, &[Rename, View, Edit]),
            Section(None, &[Copy, Move, Create, Delete, DeletePermanently]),
            Section(None, &[FindText, ReplaceText]),
            Section(None, &[Batch, CopyTo, MoveTo]),
            Section(None, &[Synchronize, Transfers]),
        ],
    },
    Menu {
        title: "menu.select",
        id: "select-menu",
        sections: &[
            Section(None, &[Mark, MarkRange, All, Invert]),
            Section(None, &[MarkMask, UnmarkMask]),
        ],
    },
    Menu {
        title: "menu.search",
        id: "search-menu",
        sections: &[
            Section(None, &[Search, QuickFind, Next]),
            Section(None, &[Filter, ClearFilter]),
        ],
    },
    Menu {
        title: "menu.network",
        id: "network-menu",
        sections: &[
            Section(None, &[Servers, EnterHost, Connect, Session]),
            Section(None, &[ImportXml]),
            Section(None, &[Stream]),
            Section(None, &[Transfers]),
        ],
    },
    Menu {
        title: "settings.sections.tools",
        id: "tools-menu",
        sections: &[
            Section(Some("menu.analysis"), &[Measure, Map, Details, Sqlite]),
            Section(
                Some("settings.sections.terminal"),
                &[LocalShell, Focus, SendCommand, Colors],
            ),
            Section(None, &[TerminalLock, LockAll]),
            Section(None, &[Shortcuts]),
            Section(
                None,
                &[
                    CreateSshKey,
                    ConvertSshKey,
                    CertificateKey,
                    PublicKeyAssistant,
                ],
            ),
            Section(
                None,
                &[
                    AgentKeys,
                    SavedCredentials,
                    ChangePassword,
                    MasterPassword,
                    ConfigurationPassphrase,
                ],
            ),
            Section(None, &[ExportSettings, Import, ImportXml, ImportText]),
            Section(Some("menu.commands.launch"), &[Launch, Manage]),
        ],
    },
    Menu {
        title: "menu.view",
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
        title: "menu.window",
        id: "window-menu",
        sections: &[
            Section(Some("menu.tabs"), &[Reopen, Detach]),
            Section(
                Some("menu.panes"),
                &[Columns, Rows, Swap, LinkFolders, Close],
            ),
            Section(
                Some("menu.workspace"),
                &[OpenWorkspace, SaveWorkspace, Workspace, Remember, Startup],
            ),
        ],
    },
    Menu {
        title: "menu.config",
        id: "config-menu",
        sections: &[
            Section(None, &[Settings, Appearance, Language, Bars]),
            Section(None, &[Import, Undo]),
        ],
    },
    Menu {
        title: "menu.help",
        id: "help-menu",
        sections: &[
            Section(None, &[Handbook, Shortcuts]),
            Section(None, &[Diagnostics, Plugins]),
            Section(None, &[About, CheckUpdates]),
        ],
    },
];
