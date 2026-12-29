//! One set of commands drives the menu, keyboard and customizable bars.
use super::*;
use crate::actions::ToggleMenuWithAlt;
use gpui_kit::component::{
    Theme,
    menu::{PopupMenu, PopupMenuItem},
};
use itinavis_files_ui::{ActivityKind, FileDesign, FileLayout, PaneCommand, menu_panel};
use itinavis_plugins::{Plugin, enabled};
use itinavis_ui_components::ButtonCustomVariant;
use serde::{Deserialize, Serialize};
mod bars;
mod connection;
pub(crate) use connection::ConnectionButton;
mod context;
pub(super) use context::{action_icon, bind_context_menu};
mod desktop;
mod dialogs;
mod layout;
mod native;
use desktop::{DesktopMenu, NativeMenu};
mod pinned_commands;
pub(crate) use bars::{Bar, Bars, MenuRow};
pub(crate) use layout::{MENUS, Menu};
pub(super) use native::bind_native_commands;
#[cfg(test)]
mod tests;

pub(crate) fn menu_button_colors(theme: &Theme) -> (Hsla, Hsla, Hsla) {
    let ink = theme.foreground;
    let hover = theme.title_bar.blend(ink.opacity(0.13));
    let open = theme.title_bar.blend(ink.opacity(0.23));
    (ink, hover, open)
}

macro_rules! items {
    ($($(#[$attr:meta])* $item:ident => ($label:literal,$key:literal)),+ $(,)?) => {
        #[derive(Clone,Copy,Debug,Eq,PartialEq,Serialize,Deserialize)]
        #[serde(rename_all="snake_case")]
        pub(crate) enum Item { $($(#[$attr])* $item),+ }
        impl Item {
            pub(super) const ALL:&[Self]=&[$(Self::$item),+];
            pub(super) fn label(self)->&'static str { match self { $(Self::$item=>$label),+ } }
            pub(super) fn plugin_action(self) -> &'static str { match self { $(Self::$item=>stringify!($item)),+ } }
            pub(crate) fn default_key(self)->&'static str { match self { $(Self::$item=>$key),+ } }
        }
    }
}

items! {
    Rename => ("files.rename", "F2"),
    Batch => ("batch.title", "Ctrl+M"),
    View => ("common.preview", "F3"),
    Properties => ("properties.title", "Alt+Enter"),
    Versions => ("versions.title", ""),
    Edit => ("common.edit", "F4"),
    NewFile => ("editor.new", ""),
    ExternalEditor => ("editor.external", ""),
    Copy => ("common.copy", "F5"),
    Move => ("common.move", "F6"),
    CopyTo => ("transfer.actions.copy_to", ""),
    MoveTo => ("transfer.actions.move_to", ""),
    Create => ("files.mkdir", "F7"),
    Delete => ("common.delete", "F8"),
    DeletePermanently => ("transfer.delete.permanent", "Shift+Delete"),
    Open => ("common.open", "Enter"),
    Path => ("files.open.path", "Ctrl+L"),
    Refresh => ("common.refresh", "Ctrl+R"),
    Transfers => ("transfer.title", "Ctrl+J"),
    Synchronize => ("sync.folders", ""),
    LinkFolders => ("navigation.linked", ""),
    Sqlite => ("sql.menu", ""),
    Mark => ("menu.items.mark", "Insert"),
    MarkRange => ("selection.block", "Shift+Space"),
    All => ("menu.items.all", "Ctrl+A"),
    Invert => ("menu.items.invert", ""),
    MarkMask => ("selection.mask", ""),
    UnmarkMask => ("selection.unmark_mask", ""),
    Filter => ("filter.title", "Ctrl+F12"),
    ClearFilter => ("filter.clear", "Ctrl+F10"),
    FindText => ("common.find", ""),
    ReplaceText => ("editor.search.replace", ""),
    Search => ("search.files", "Ctrl+F"),
    QuickFind => ("filter.find_list", ""),
    Next => ("filter.find_list_next", "Ctrl+G"),
    Measure => ("selection.measure_or_mark", "Space"),
    Map => ("usage.map.title", "Ctrl+Shift+S"),
    Details => ("usage.scan.details", "Ctrl+Shift+E"),
    Bookmarks => ("bookmarks.title", "Ctrl+D"),
    Drive => ("drives.choose", "Alt+D"),
    Focus => ("menu.items.terminal", "Ctrl+↓"),
    LocalShell => ("tabs.new_tab.shell", "Ctrl+Alt+P"),
    Stream => ("stream.session", ""),
    SendCommand => ("command.dispatch.dispatch", "Ctrl+Shift+M"),
    TerminalLock => ("terminal.lock.toggle", "Ctrl+Alt+K"),
    LockAll => ("terminal.lock.toggle_all", ""),
    Quick => ("viewer.quick", "Ctrl+Q"),
    Servers => ("ssh.sidebar.servers", "Ctrl+N"),
    EnterHost => ("ssh.sidebar.quick_connect", "Alt+Q"),
    #[serde(alias = "quick_connect")]
    Connect => ("ssh.quick.connect", "Alt+Shift+Q"),
    CreateSshKey => ("key_tools.create", ""),
    ConvertSshKey => ("key_tools.convert", ""),
    CertificateKey => ("key_tools.certificate", ""),
    PublicKeyAssistant => ("ssh.public_key.title", ""),
    ChangePassword => ("key_tools.password", ""),
    MasterPassword => ("master.menu", ""),
    ConfigurationPassphrase => ("key_tools.configuration", ""),
    ExportSettings => ("key_tools.export", ""),
    ImportText => ("legacy.text.title", ""),
    AgentKeys => ("ssh.access.keys", ""),
    SavedCredentials => ("ssh.access.accounts", ""),
    Computer => ("drives.all", ""),
    Sidebar => ("ssh.sidebar.title", ""),
    Session => ("tabs.connect", ""),
    Workspace => ("layout.current", "Ctrl+Shift+L"),
    Remember => ("layout.remember",""),
    Startup => ("layout.startup", "Ctrl+Alt+L"),
    Colors => ("layout.colors", "Ctrl+Shift+P"),
    Design => ("files.design", ""),
    List => ("columns.list", ""),
    Branch => ("menu.items.branch", "Ctrl+B"),
    Brief => ("menu.items.brief", "Ctrl+F1"),
    Detailed => ("menu.items.detailed", "Ctrl+F2"),
    SmallIcons => ("files.view.small_icons", ""),
    LargeIcons => ("files.view.large_icons", ""),
    Gallery => ("files.view.gallery", ""),
    Hidden => ("settings.list.show_hidden", ""),
    Brackets => ("files.brackets", ""),
    ResetTab => ("menu.items.inherit", ""),
    New => ("tabs.new", "Ctrl+T"),
    NewWindow => ("window.new", "Ctrl+Alt+N"),
    SaveWorkspace => ("snapshot.save", ""),
    OpenWorkspace => ("snapshot.open", ""),
    Detach => ("tabs.detach", "Ctrl+Alt+W"),
    Reopen => ("tabs.reopen", "Ctrl+Alt+T"),
    CloseTab => ("tabs.close", "Ctrl+W"),
    CloseWindow => ("menu.items.close_window", ""),
    Columns => ("pane.columns", "Ctrl+Shift+T"),
    Rows => ("pane.rows", ""),
    Swap => ("menu.items.swap", "Ctrl+U"),
    Close => ("pane.close", "Ctrl+Shift+W"),
    Settings => ("menu.settings", "Ctrl+,"),
    Bars => ("toolbar.title", ""),
    Import => ("import.settings", ""),
    ImportXml => ("plugins.import_xml", ""),
    Undo => ("import.undo", ""),
    Theme => ("theme.switch", ""),
    Appearance => ("settings.theme", ""),
    Language => ("menu.language", ""),
    Launch => ("menu.commands.add_command", ""),
    Manage => ("menu.commands.manage", ""),
    Shortcuts => ("menu.commands.keys", "F1"),
    Handbook => ("menu.manual", ""),
    Diagnostics => ("menu.diagnostics", ""),
    Plugins => ("plugins.status", ""),
    About => ("menu.about", ""),
    CheckUpdates => ("update.check", ""),
}
impl From<PaneCommand> for Item {
    fn from(cmd: PaneCommand) -> Self {
        match cmd {
            PaneCommand::Quick => Self::Quick,
            PaneCommand::View => Self::View,
            PaneCommand::Edit => Self::Edit,
            PaneCommand::Copy => Self::CopyTo,
            PaneCommand::Move => Self::MoveTo,
            PaneCommand::Create => Self::Create,
            PaneCommand::Delete => Self::Delete,
        }
    }
}
impl Item {
    // Keep saved layouts intact when a module is removed. This gate applies
    // both to commands reached by keyboard and to every rendered menu/bar.
    pub(crate) fn available(self) -> bool {
        use Item::*;
        match self {
            Servers | Sidebar | Session | Connect | EnterHost | Focus | New | Columns | Rows => {
                self.available_with(enabled)
            }
            _ => self.available_with(|p| itinavis_plugins::menu_action(p, self.plugin_action())),
        }
    }

    fn available_with(self, has: impl Fn(Plugin) -> bool + Copy) -> bool {
        use Item::*;
        match self {
            Servers | Sidebar if has(Plugin::Import) => true,
            Servers | Sidebar | Session => {
                remote::ssh_terminal_available(has)
                    || [
                        Plugin::Sftp,
                        Plugin::Ftp,
                        Plugin::S3,
                        Plugin::WebDav,
                        Plugin::Http,
                        Plugin::Rclone,
                    ]
                    .into_iter()
                    .any(has)
            }
            Connect if has(Plugin::Serial) => true,
            Connect | EnterHost => {
                remote::ssh_terminal_available(has)
                    || has(Plugin::Sftp)
                    || has(Plugin::Telnet)
                    || has(Plugin::Raw)
            }
            AgentKeys | SavedCredentials | CreateSshKey | ConvertSshKey | CertificateKey
            | PublicKeyAssistant | ChangePassword => has(Plugin::Ssh),
            Stream => [Plugin::Telnet, Plugin::Raw, Plugin::Serial]
                .into_iter()
                .any(has),
            LocalShell => has(Plugin::LocalTerminal),
            SendCommand | TerminalLock | LockAll | Colors => has(Plugin::Terminal),
            Focus => has(Plugin::Terminal) || has(Plugin::Files),
            New | Columns | Rows => {
                has(Plugin::Files)
                    || has(Plugin::LocalTerminal)
                    || Servers.available_with(has)
                    || Stream.available_with(has)
            }
            FindText => {
                has(Plugin::Search)
                    || has(Plugin::Terminal)
                    || has(Plugin::Viewer)
                    || has(Plugin::Editor)
            }
            ReplaceText => has(Plugin::Editor),
            Search => has(Plugin::Search),
            Map | Details => has(Plugin::Analysis),
            View | Quick | Gallery => has(Plugin::Viewer),
            Edit | NewFile => has(Plugin::Editor),
            Sqlite => has(Plugin::Sql),
            Import | ImportXml | ImportText | Undo => has(Plugin::Import),
            MasterPassword | ConfigurationPassphrase | ExportSettings => true,
            Copy | CopyTo | Move | MoveTo | Delete | DeletePermanently | Synchronize
            | Transfers => has(Plugin::Transfers),
            Versions => has(Plugin::S3),
            Rename | Batch | Properties | ExternalEditor | Create | Open | Path | Refresh
            | LinkFolders | Mark | MarkRange | All | Invert | MarkMask | UnmarkMask | Filter
            | ClearFilter | QuickFind | Next | Measure | Bookmarks | Drive | Computer | Design
            | List | Branch | Brief | Detailed | SmallIcons | LargeIcons | Hidden | Brackets
            | ResetTab | Reopen | Launch | Manage => has(Plugin::Files),
            Workspace | Remember | Startup | NewWindow | SaveWorkspace | OpenWorkspace | Detach
            | CloseTab | CloseWindow | Swap | Close | Settings | Bars | Theme | Appearance
            | Language | Shortcuts | Handbook | Diagnostics | Plugins | About | CheckUpdates => {
                true
            }
        }
    }

    pub(super) fn for_layout(self, legacy: bool) -> Self {
        match (self, legacy) {
            (Self::New, true) => Self::Columns,
            (Self::CloseTab, true) => Self::Close,
            (Self::Columns, true) => Self::New,
            (Self::Close, true) => Self::CloseTab,
            _ => self,
        }
    }

    fn menu_title(self) -> String {
        label(match self {
            Self::Rename => "menu.items.rename",
            Self::View => "menu.items.view",
            Self::Edit => "menu.items.edit",
            Self::Move => "menu.items.move",
            Self::Create => "menu.items.create",
            Self::Delete => "menu.items.delete",
            Self::Settings => "menu.preferences",
            _ => self.label(),
        })
    }

    fn shortcut(self, legacy: bool) -> &'static str {
        NativeMenu::shortcut(self).unwrap_or_else(|| self.for_layout(legacy).default_key())
    }
}

struct Popup {
    index: usize,
    animate: bool,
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
    pinned_scroll: ScrollHandle,
    pinned_hover: bool,
    alt_pressed_here: Option<AltSnapshot>,
    popup: Option<Popup>,
}

// Windows can consume Print Screen without a key-down visible to GPUI.
// Compare the two ends of the Alt press without opening or reading the clipboard.
#[derive(Clone, Copy, Default)]
struct AltSnapshot {
    print_screen: i16,
    sequence: u32,
    image: bool,
}

#[cfg(test)]
impl Global for AltSnapshot {}

impl AltSnapshot {
    fn sample(_cx: &App) -> Self {
        #[cfg(test)]
        if let Some(sample) = _cx.try_global::<Self>() {
            return *sample;
        }
        NativeMenu::sample_alt()
    }

    fn captured_screen(self, release: Self) -> bool {
        // The low bit on press may belong to an earlier screenshot. On
        // release it is a useful hint, but other processes can consume it.
        self.print_screen < 0
            || release.print_screen != 0
            || (release.sequence != self.sequence && release.image)
    }
}

impl MenuState {
    // Windows may consume Tab and deliver only the modifier snapshot on
    // activation. A press never carries over between two active windows.
    pub(super) fn cancel_alt(&mut self) {
        self.alt_pressed_here = None;
    }
}

impl Workspace {
    fn find_shortcut(&self, cx: &App) -> &'static str {
        if self.preview.is_none()
            && self
                .files
                .get(&self.active)
                .is_some_and(|slot| slot.terminal_tab)
        {
            Shell::find_shortcut(cx.platform_info().is_mac())
        } else {
            "Ctrl+F"
        }
    }

    pub(crate) fn toggle_find(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = &self.preview {
            if view.editing {
                if let Some(editor) = &self.editor {
                    editor.update(cx, |ed, cx| ed.toggle_search(false, win, cx));
                }
            } else {
                view.pane.update(cx, |pane, cx| pane.toggle_find(win, cx));
            }
        } else if let Some(shell) = self
            .shell()
            .filter(|_| self.files[&self.active].terminal_tab)
        {
            shell.update(cx, |s, cx| s.toggle_search(win, cx));
        } else {
            self.perform(Item::FindText, win, cx);
        }
    }

    fn checked(&self, cmd: Item, cx: &App) -> bool {
        if !self.files.contains_key(&self.active) {
            return false;
        }
        match cmd {
            Item::FindText => match &self.preview {
                Some(view) if view.editing => self
                    .editor
                    .as_ref()
                    .is_some_and(|ed| ed.read(cx).find_open(cx)),
                Some(view) => view.pane.read(cx).find_open(),
                None => {
                    self.files[&self.active].terminal_tab
                        && self.shell().is_some_and(|s| s.read(cx).find_open())
                }
            },
            Item::Hidden => self.tab_options(self.active).show_hidden,
            Item::Brackets => self.tab_options(self.active).brackets,
            Item::Branch => self.active_pane(cx).branch_view(),
            Item::Brief => self.active_pane(cx).brief(),
            Item::Detailed => {
                let pane = self.active_pane(cx);
                !pane.brief()
                    && pane.layout() == FileLayout::List
                    && pane.navigation() != itinavis_files_ui::Navigation::Columns
            }
            Item::SmallIcons => self.active_pane(cx).layout() == FileLayout::SmallIcons,
            Item::LargeIcons => self.active_pane(cx).layout() == FileLayout::LargeIcons,
            Item::Gallery => self.active_pane(cx).layout() == FileLayout::Gallery,
            Item::Servers | Item::Sidebar => self.servers_visible(),
            Item::Quick => self
                .preview
                .as_ref()
                .is_some_and(|p| p.source == self.active),
            Item::Map => self.active_pane(cx).map_open(),
            Item::LinkFolders => self.linked.is_some(),
            _ => false,
        }
    }

    fn file_action(cmd: Item) -> bool {
        use Item::*;
        matches!(
            cmd,
            Open | Rename
                | Batch
                | View
                | Properties
                | Versions
                | Edit
                | NewFile
                | ExternalEditor
                | Copy
                | Move
                | CopyTo
                | MoveTo
                | Create
                | Delete
                | DeletePermanently
                | Synchronize
                | Path
                | Refresh
                | Mark
                | MarkRange
                | All
                | Invert
                | MarkMask
                | UnmarkMask
                | Filter
                | ClearFilter
                | Search
                | QuickFind
                | Next
                | Measure
                | Map
                | Details
                | Bookmarks
                | Drive
                | Quick
                | Design
                | List
                | Branch
                | Brief
                | Detailed
                | SmallIcons
                | LargeIcons
                | Gallery
                | Computer
                | Brackets
                | Hidden
        )
    }

    // A second search from the open form starts in the same file pane.
    // Never use the activity's inert backing location as a file provider.
    fn search_source(&self, cx: &App) -> Option<&Entity<FilePane>> {
        let current = self.files.get(&self.active)?;
        let slot = if let Some(origin) = current.pane.read(cx).activity_origin(cx) {
            self.files.values().find(|s| s.pane.entity_id() == origin)?
        } else {
            current
        };
        (!slot.terminal_tab
            && slot.resume.is_none()
            && slot.attempt.is_none()
            && !self.expanded
            && slot.pane.read(cx).ready()
            && slot.session.as_ref().is_none_or(|s| !s.disconnected()))
        .then_some(&slot.pane)
    }

    fn reason(&self, cmd: Item, cx: &App) -> Option<&'static str> {
        use Item::*;
        if cmd == Reopen {
            return self.closed.is_empty().then_some("menu.no_closed");
        }
        let Some(slot) = self.files.get(&self.active) else {
            return (!matches!(
                cmd,
                NewWindow
                    | CloseWindow
                    | Settings
                    | Theme
                    | Transfers
                    | About
                    | CheckUpdates
                    | Shortcuts
                    | Handbook
                    | Diagnostics
                    | Plugins
                    | Import
                    | ImportXml
                    | Servers
                    | CreateSshKey
                    | ConvertSshKey
                    | CertificateKey
                    | PublicKeyAssistant
                    | ChangePassword
                    | MasterPassword
                    | ConfigurationPassphrase
                    | ExportSettings
                    | ImportText
                    | AgentKeys
                    | SavedCredentials
                    | Connect
                    | EnterHost
                    | Sidebar
            ))
            .then_some("window.empty");
        };
        let p = slot.pane.read(cx);
        if cmd == ReplaceText {
            return (!self.preview.as_ref().is_some_and(|p| p.editing)
                || !self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.read(cx).can_replace()))
            .then_some("menu.requires.editor");
        }
        if cmd == FindText {
            if let Some(view) = &self.preview {
                let available = if view.editing {
                    self.editor
                        .as_ref()
                        .is_some_and(|ed| ed.read(cx).can_find(cx))
                } else {
                    view.pane.read(cx).can_find_text()
                };
                return (!available).then_some("menu.requires.text");
            }
            if slot.terminal_tab {
                return self
                    .shell()
                    .is_none_or(|s| s.read(cx).locked())
                    .then_some("menu.requires.text");
            }
        }
        if cmd == FindText && !Search.available() {
            return Some("plugins.unavailable");
        }
        if matches!(cmd, Search | FindText) {
            return self
                .search_source(cx)
                .is_none()
                .then_some("menu.requires.dir");
        }
        let file_actions = Self::file_action(cmd);
        if file_actions
            && (slot.terminal_tab
                || slot.attempt.is_some()
                || p.is_activity()
                || slot.resume.is_some()
                || self.expanded)
        {
            return Some("menu.requires.pane");
        }
        match cmd {
            _ if p.is_computer()
                && file_actions
                && !matches!(
                    cmd,
                    Open | Path | Refresh | Drive | Computer | Bookmarks | Design
                ) =>
            {
                Some("menu.requires.dir")
            }
            View if p.on_folder() => None,
            DeletePermanently if !p.folder().source.can_recycle() => Some("menu.requires.local"),
            Rename | Batch | Move | MoveTo | Delete | DeletePermanently | Create | NewFile
                if !p.writable() =>
            {
                Some("storage.ro")
            }
            Rename if !p.has_single_selection() => Some("menu.requires.single"),
            Batch if !p.has_selection() => Some("menu.requires.selection"),
            Batch if !p.can_batch_rename() => Some("batch.error.unsupported"),
            Properties if !properties::available(p) => Some("menu.requires.single"),
            Synchronize if self.sync_pair(cx).is_none() => Some("sync.needs_pair"),
            LinkFolders if self.linked.is_none() && self.sync_pair(cx).is_none() => {
                Some("sync.needs_pair")
            }
            Versions if p.folder().source.versions().is_none() => Some("versions.unsupported"),
            View | Edit | ExternalEditor | Versions if p.selected_file_path().is_none() => {
                Some("menu.requires.file")
            }
            ExternalEditor if p.folder().source.is_remote() => Some("menu.requires.local"),
            Copy | Move | CopyTo | MoveTo | Delete | DeletePermanently
                if !p.has_selection() || !p.ready() =>
            {
                Some("menu.requires.selection")
            }
            Copy | Move
                if self.destination(cx).is_none()
                    && (cmd == Move || self.duplicate_target(cx).is_none()) =>
            {
                Some("menu.requires.destination")
            }
            Create if !p.can_create() => Some("menu.requires.dir"),
            Mark if p.current().is_none() || !p.ready() => Some("menu.requires.selection"),
            Measure if !p.can_mark_cursor() => Some("menu.requires.selection"),
            Computer if p.folder().source.is_remote() => Some("menu.requires.local"),
            Quick if self.preview.is_none() && p.on_parent() => Some("menu.requires.selection"),
            Manage if self.settings.bars.commands.is_empty() => Some("menu.no_commands"),
            SendCommand | LockAll if !self.files.values().any(|slot| slot.shell.is_some()) => {
                Some("terminal.missing")
            }
            TerminalLock if slot.shell.is_none() => Some("terminal.missing"),
            Close | CloseTab | Session if self.locked(self.active, cx) => {
                Some("terminal.lock.locked")
            }
            Close
                if self.groups[&self.group(self.active)]
                    .tabs
                    .iter()
                    .any(|id| self.files[id].pinned) =>
            {
                Some("pane.unpin_first")
            }
            CloseTab if slot.pinned => Some("pane.unpin_first"),
            Swap if self.groups.len() < 2 => Some("menu.requires.another"),
            ResetTab
                if slot.temporary_options == Default::default()
                    && p.design_override().is_none()
                    && p.columns() == &self.settings.columns_for(self.group(self.active)) =>
            {
                Some("settings.already_default")
            }
            Undo if self.settings.imported.restore.is_none() => Some("import.no_backup"),
            Session if self.connecting => Some("ssh.connecting"),
            Focus if !self.can_focus_command(cx) => Some("menu.requires.command"),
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
        if !cmd.available() {
            return;
        }
        // A pending remote destination has no rows. Never apply a file
        // operation to the invisible selection restored by cancellation.
        if Self::file_action(cmd) && !matches!(cmd, Path | Refresh) && self.interrupt_listing(cx) {
            match cmd {
                // Keep Space's selection behavior after restoring the old
                // cursor, without starting another SFTP traversal.
                Measure => return self.update_pane(cx, FilePane::mark),
                Mark | MarkRange | Filter | ClearFilter | Bookmarks | Drive => {}
                _ => return,
            }
        }
        if let Some(reason) = self.reason(cmd, cx) {
            self.notice = Some(label(reason));
            cx.notify();
            return;
        }
        match cmd {
            Rename => self.update_pane(cx, |pane, cx| pane.begin_rename(win, cx)),
            Batch => self.update_pane(cx, |p, cx| p.batch_rename(win, cx)),
            View => self.view_file(win, cx),
            Properties => self.property_dialog(win, cx),
            Versions => self.version_dialog(win, cx),
            Edit | NewFile => self.edit_document(cmd == NewFile, win, cx),
            ExternalEditor => self.edit_file(cx),
            Copy | CopyTo => self.copy_file(win, cx),
            Move | MoveTo => self.confirm_move(win, cx),
            Delete | DeletePermanently => self.confirm_delete(cmd == DeletePermanently, win, cx),
            Create => self.create_folder_dialog(win, cx),
            Open => self.update_pane(cx, FilePane::open),
            Path => self.update_pane(cx, |p, cx| p.edit_path(win, cx)),
            Refresh => self.update_pane(cx, FilePane::reload),
            Transfers => self.toggle_transfers(cx),
            Synchronize => self.sync_dialog(win, cx),
            LinkFolders => self.link_folders(cx),
            Sqlite => self.open_sqlite(cx),
            Mark => self.update_pane(cx, |p, cx| {
                p.mark(cx);
                p.step(1, cx)
            }),
            MarkRange => self.update_pane(cx, FilePane::mark_range),
            All => self.update_pane(cx, FilePane::mark_all),
            Invert => self.update_pane(cx, FilePane::invert_marks),
            MarkMask | UnmarkMask => self.mask_dialog(cmd, win, cx),
            Filter => self.update_pane(cx, |p, cx| p.edit_filter(win, cx)),
            ClearFilter => self.update_pane(cx, FilePane::clear_filter),
            FindText | ReplaceText => {
                if let Some(view) = &self.preview {
                    if view.editing {
                        if let Some(editor) = &self.editor {
                            editor.update(cx, |ed, cx| ed.menu_search(cmd == ReplaceText, win, cx));
                        }
                    } else {
                        view.pane.update(cx, |pane, cx| pane.find_text(win, cx));
                    }
                } else if self.files[&self.active].terminal_tab {
                    if let Some(shell) = self.shell() {
                        shell.update(cx, |s, cx| s.open_search(win, cx));
                    }
                } else {
                    self.perform(Search, win, cx);
                }
            }
            Search => {
                if let Some(pane) = self.search_source(cx) {
                    pane.update(cx, |p, cx| p.search_files(win, cx));
                }
            }
            QuickFind => self.search_dialog(win, cx),
            Next => self.update_pane(cx, FilePane::find_next),
            Measure => self.update_pane(cx, FilePane::measure),
            Map => self.update_pane(cx, |p, cx| p.analysis_menu(win, cx)),
            Details => self.update_pane(cx, |p, cx| p.scan_details(win, cx)),
            Bookmarks => self.bookmark_menu(win, cx),
            Drive => self.open_drives(None, win, cx),
            Computer => self.update_pane(cx, FilePane::show_computer),
            SaveWorkspace => self.save_named(win, cx),
            OpenWorkspace => self.open_named(win, cx),
            NewWindow => self.new_window(None, win, cx),
            Detach => self.new_window(Some(self.active), win, cx),
            Focus => self.focus_command(win, cx),
            LocalShell => self.local_terminal_dialog(self.active, win, cx),
            Stream => self.stream_dialog(self.active, win, cx),
            SendCommand => self.send_dialog(win, cx),
            TerminalLock | LockAll => self.lock_dialog(self.active, cmd == LockAll, win, cx),
            Quick => self.toggle_preview(cx),
            Servers | Sidebar => self.toggle_servers(win, cx),
            Connect if self.files.is_empty() => self.connect_from_home(win, cx),
            Connect => self.open_connection_form(win, cx),
            EnterHost => self.enter_host_dialog(win, cx),
            CreateSshKey => self.key_tool(remote::KeyTool::Create, win, cx),
            ConvertSshKey => self.key_tool(remote::KeyTool::Convert, win, cx),
            CertificateKey => self.key_tool(remote::KeyTool::Certificate, win, cx),
            PublicKeyAssistant => self.public_key_assistant(win, cx),
            ChangePassword => self.manage_credentials(win, cx),
            MasterPassword => self.master_password(win, cx),
            ConfigurationPassphrase => self.configuration_passphrase(win, cx),
            ExportSettings => self.export_settings(win, cx),
            ImportText => self.import_server_text(win, cx),
            AgentKeys => self.manage_agent_keys(win, cx),
            SavedCredentials => self.manage_credentials(win, cx),
            Session => self.connect_dialog(win, cx),
            Workspace => self.environment_dialog(view::Purpose::Current, win, cx),
            Remember => self.environment_dialog(view::Purpose::Remember, win, cx),
            Startup => self.environment_dialog(view::Purpose::Startup, win, cx),
            Colors => self.colors_dialog(win, cx),
            Design => self.listing_settings(win, cx),
            List => self.update_pane(cx, |p, cx| p.edit_columns(win, cx)),
            Branch => self.update_pane(cx, FilePane::toggle_branch_view),
            Brief | Detailed => self.update_pane(cx, |p, cx| p.set_brief(cmd == Brief, cx)),
            SmallIcons | LargeIcons | Gallery => self.update_pane(cx, |p, cx| {
                let layout = match cmd {
                    SmallIcons => FileLayout::SmallIcons,
                    LargeIcons => FileLayout::LargeIcons,
                    _ => FileLayout::Gallery,
                };
                p.set_layout(layout, cx)
            }),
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
                        p.set_design(None, cx);
                        p.set_columns(self.settings.columns_for(self.group(self.active)), cx);
                    }
                });
                cx.notify();
            }
            New => self.choose_tab(self.active, None, win, cx),
            Reopen => self.reopen_tab(win, cx),
            CloseTab => self.close_tab_selection(self.active, win, cx),
            CloseWindow => {
                if self.request_exit(win, cx) {
                    win.remove_window();
                }
            }
            Columns => self.choose_tab(self.active, Some(SplitAxis::Columns), win, cx),
            Rows => self.choose_tab(self.active, Some(SplitAxis::Rows), win, cx),
            Swap => self.swap_panes(cx),
            Close => self.close_active(win, cx),
            Settings => self.preferences(win, cx),
            Bars => self.customize(win, cx),
            Import => self.import_settings(win, cx),
            ImportXml => self.import_server_xml(win, cx),
            Undo => self.undo_import_dialog(win, cx),
            Theme => {
                self.settings.appearance = settings::Appearance::opposite(cx.theme().is_dark());
                self.settings.appearance.apply(win, cx);
                self.save_settings(cx);
            }
            Appearance => self.appearance_settings(win, cx),
            Language => self.preferences(win, cx),
            Launch | Manage => self.launch_dialog((cmd == Manage).then_some(0), win, cx),
            Plugins => self.show_plugins(win, cx),
            CheckUpdates => {
                updates::check_from_menu(cx);
                self.help_dialog(About, win, cx);
            }
            Shortcuts | About | Handbook | Diagnostics => self.help_dialog(cmd, win, cx),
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

    // The tab can keep an explicit design even when it happens to match the
    // pane default. Exactly one entry explains which policy is in effect.
    fn design_choices(
        &self,
        previous: Option<FocusHandle>,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let owner = cx.weak_entity();
        let tab = self.active;
        let selected = self.active_pane(cx).design_override();
        let default = self.tab_options(tab).design;
        move |menu, win, _| {
            let choice = |design: Option<FileDesign>| {
                let owner = owner.clone();
                let title = match design {
                    Some(design) => label(design.label_key()),
                    None => format!(
                        "{} · {}",
                        label("files.style.default"),
                        label(default.label_key())
                    ),
                };
                PopupMenuItem::new(title)
                    .checked(design == selected)
                    .on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            w.close_menu(win, cx);
                            if w.active == tab && w.reason(Item::Design, cx).is_none() {
                                w.update_pane(cx, |p, cx| p.set_design(design, cx));
                                cx.notify();
                            }
                        });
                    })
            };
            let mut menu = menu
                .accessibility_label(label("files.design"))
                .when_some(previous.clone(), |m, f| m.action_context(f))
                .min_w((win.rem_size() * 20.).min(win.viewport_size().width - px(16.)))
                .scrollable(true);
            for design in FileDesign::ALL {
                menu = menu.item(choice(Some(design)));
            }
            let owner = owner.clone();
            menu.separator().item(choice(None)).item(
                PopupMenuItem::new(label("files.style.preferences")).on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        w.close_menu(win, cx);
                        w.perform(Item::Design, win, cx);
                    });
                }),
            )
        }
    }

    fn open_menu(&mut self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.bars.has_menu_button(index) {
            return;
        }
        let animate = self.menus.popup.is_none();
        let previous = self
            .menus
            .popup
            .take()
            .and_then(|v| v.previous)
            .or_else(|| win.focused(cx));
        let popup = self.build_main_menu_popup(index, previous.clone(), win, cx);
        let dismiss = cx.subscribe_in(&popup, win, |w, menu, _: &DismissEvent, win, cx| {
            if w.menus.popup.as_ref().is_some_and(|p| p.menu == *menu) {
                w.close_menu(win, cx);
            }
        });
        let focus = popup.focus_handle(cx);
        focus.focus(win, cx);
        self.menus.popup = Some(Popup {
            index,
            animate,
            menu: popup,
            focus,
            previous,
            _dismiss: dismiss,
        });
        cx.notify();
    }

    fn build_main_menu_popup(
        &self,
        index: usize,
        previous: Option<FocusHandle>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PopupMenu> {
        let layout = &MENUS[index];
        let items = self.settings.bars.visible_menu(index);
        let mut groups = Vec::new();
        for child in layout.submenus() {
            if self.settings.bars.has_menu(child) {
                let submenu = self.build_main_menu_popup(child, previous.clone(), win, cx);
                groups.push(PopupMenuItem::submenu(label(MENUS[child].title), submenu));
            }
        }
        let mut submenus = Vec::new();
        for cmd in items.iter().filter_map(MenuRow::item) {
            let available = self.reason(cmd, cx).is_none();
            let submenu = match cmd {
                Item::ChangePassword if available => self.password_choices(win, cx),
                Item::New => self.tab_choices(self.active, None, previous.clone(), win, cx),
                Item::Design if available => {
                    let choices = self.design_choices(previous.clone(), cx);
                    Some(PopupMenu::build(win, cx, choices))
                }
                Item::Bookmarks if available => {
                    Some(self.bookmark_choices(previous.clone(), win, cx))
                }
                Item::Map | Item::Search => {
                    let kind = if cmd == Item::Map {
                        ActivityKind::Space
                    } else {
                        ActivityKind::Search
                    };
                    let source = if cmd == Item::Search {
                        self.search_source(cx)
                    } else {
                        (available && self.active_pane(cx).ready())
                            .then(|| &self.files[&self.active].pane)
                    }
                    .map(|pane| (pane.downgrade(), pane.read(cx).on_folder()));
                    if source.is_some() || self.activities.has(kind) {
                        Some(
                            self.activities
                                .choices(kind, source, previous.clone(), win, cx),
                        )
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(submenu) = submenu {
                submenus.push((cmd, submenu));
            }
        }
        let owner = cx.weak_entity();
        PopupMenu::build(win, cx, |mut menu, win, cx| {
            menu = menu
                .accessibility_label(label(layout.title))
                .scrollable(true)
                .min_w((win.rem_size() * 28.).min(win.viewport_size().width - px(16.)))
                .max_w((win.rem_size() * 33.).min(win.viewport_size().width - px(16.)))
                .max_h((win.viewport_size().height - win.rem_size() * 2.75).max(px(64.)));
            if let Some(f) = &previous {
                menu = menu.action_context(f.clone());
            }
            let mut last_group = None;
            for row in &items {
                let group = layout.group(row);
                if last_group != Some(group) {
                    if last_group.is_some() {
                        menu = menu.separator();
                    }
                    if let Some(title) = layout.heading(group) {
                        menu = menu.label(label(title));
                    }
                    last_group = Some(group);
                }
                let owner = owner.clone();
                if let Some(cmd) = row.item() {
                    if let Some((_, submenu)) = submenus.iter().find(|(command, _)| *command == cmd)
                    {
                        menu = menu.item(
                            PopupMenuItem::submenu(row.title(), submenu.clone())
                                .icon(bars::toolbar_icon(cmd)),
                        );
                        continue;
                    }
                    let key = match cmd {
                        Item::FindText => self.find_shortcut(cx),
                        Item::ReplaceText => "Ctrl+R",
                        _ => row.shortcut(self.settings.legacy_pane_keys),
                    };
                    let why = self.reason(cmd, cx);
                    let title = if cmd == Item::Focus && self.command_available(self.active, cx) {
                        label("menu.items.cmdline")
                    } else {
                        row.title()
                    };
                    let checked = self.checked(cmd, cx);
                    let item = itinavis_files_ui::menu_item(title, key, why.map(label));
                    let item = if checked {
                        item.checked(true)
                    } else {
                        item.icon(bars::toolbar_icon(cmd))
                    };
                    menu = menu.item(item.on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            w.close_menu(win, cx);
                            w.perform(cmd, win, cx);
                        });
                    }));
                } else if let Some(action) = row.launcher(&self.settings.bars).cloned() {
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
            let mut addons = layout.addons().peekable();
            if addons.peek().is_some() {
                if last_group.is_some() {
                    menu = menu.separator();
                }
                menu = menu.label(label(if self.addon_file_available(cx) {
                    "plugins.commands_file"
                } else {
                    "plugins.commands"
                }));
                for addon in addons {
                    let id = addon.id.as_str();
                    let ready = self.addon_ready(addon, cx);
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(addon.name(self.settings.language).to_owned())
                            .disabled(!ready)
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |w, cx| {
                                    w.close_menu(win, cx);
                                    w.run_addon(id, win, cx);
                                });
                            }),
                    );
                }
            }
            if !groups.is_empty() && last_group.is_some() {
                menu = menu.separator();
            }
            for group in groups {
                menu = menu.item(group);
            }
            menu
        })
    }

    pub(super) fn menu_keys(&mut self, e: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        if win.has_active_dialog(cx) {
            return;
        }
        if self.menus.popup.is_none()
            && let Some(item) = Item::connection_shortcut(&e.keystroke)
        {
            self.menus.cancel_alt();
            self.perform(item, win, cx);
            win.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.menus.popup.is_none() && self.tab_keys(&e.keystroke, win, cx) {
            win.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.menus.popup.is_some() && e.keystroke.key == "f10" {
            self.close_menu(win, cx);
            win.prevent_default();
            cx.stop_propagation();
        }
    }

    pub(super) fn track_alt(
        &mut self,
        e: &ModifiersChangedEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !cx.platform_info().is_mac()
            && e.modifiers.alt
            && win.is_window_active()
            && !win.has_active_dialog(cx)
        {
            self.menus
                .alt_pressed_here
                .get_or_insert_with(|| AltSnapshot::sample(cx));
        } else {
            self.menus.cancel_alt();
        }
    }

    // GPUI emits the standalone Alt action only when no other keys intervened,
    // including chords already handled by a binding before capture_key_down.
    pub(super) fn alt_menu(
        &mut self,
        _: &ToggleMenuWithAlt,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .menus
            .alt_pressed_here
            .take()
            .is_none_or(|press| press.captured_screen(AltSnapshot::sample(cx)))
            || !win.is_window_active()
            || win.has_active_dialog(cx)
        {
            cx.propagate();
            return;
        }
        if self.menus.popup.is_some() {
            self.close_menu(win, cx);
        } else {
            self.first_menu(win, cx);
        }
    }

    pub(super) fn first_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.adjacent_menu(MENUS.len() - 1, true, win, cx);
    }

    fn adjacent_menu(
        &mut self,
        current: usize,
        forward: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let n = MENUS.len();
        for offset in 1..=n {
            let index = (current + if forward { offset } else { n - offset }) % n;
            if self.settings.bars.has_menu_button(index) {
                self.open_menu(index, win, cx);
                break;
            }
        }
    }

    pub(crate) fn title_row(&self, row: Div, win: &Window, cx: &Context<Self>) -> AnyElement {
        if NativeMenu::server_title_bar(win) {
            return row.into_any_element();
        }
        static ICON: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
        let icon = ICON.get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!(concat!(env!("OUT_DIR"), "/title.png")).to_vec(),
            ))
        });
        let (ink, _, _) = menu_button_colors(cx.theme());
        let icon = img(icon.clone()).size_4().mx_1().flex_shrink_0();
        let title = gpui_kit::component::TitleBar::new()
            .bg(cx.theme().title_bar)
            .text_color(ink)
            .on_close_window(cx.listener(|w, _, win, cx| {
                if w.request_exit(win, cx) {
                    win.remove_window();
                }
            }))
            .when(!cx.platform_info().is_mac(), |bar| bar.child(icon));
        let title = title.when(crate::administrator::active(), |bar| {
            bar.child(
                div()
                    .id("administrator-badge")
                    .test_support()
                    .flex_shrink_0()
                    .mx_1()
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .bg(cx.theme().warning)
                    .text_color(cx.theme().warning_foreground)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child("Administrator"),
            )
        });
        title.child(row.flex_1().min_w_0()).into_any_element()
    }

    pub(crate) fn window_actions(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let (ink, hover, pressed) = menu_button_colors(cx.theme());
        let variant = ButtonCustomVariant::new(cx)
            .foreground(ink)
            .hover(hover)
            .active(pressed);
        let settings = if self.files.is_empty() {
            "empty-settings"
        } else {
            "preferences"
        };
        let title = label("window.new");
        let file_button = |id: &'static str, item: Item| {
            let reason = self.reason(item, cx);
            let files = item == Item::FindText
                && self.preview.is_none()
                && !self.files[&self.active].terminal_tab;
            let title = label(if files {
                Item::Search.label()
            } else if item == Item::FindText && self.preview.is_none() {
                "terminal.history.find"
            } else {
                item.label()
            });
            let shortcut = itinavis::shortcut(if item == Item::FindText {
                self.find_shortcut(cx)
            } else {
                item.shortcut(self.settings.legacy_pane_keys)
            });
            let mut tip = format!("{title}  {shortcut}");
            if files {
                tip.push_str(&format!(" · {}", itinavis::shortcut("Alt+F7")));
            }
            if let Some(reason) = reason {
                tip.push_str(&format!(" · {}", label(reason)));
            }
            Button::new(id)
                .occlude()
                .ghost()
                .custom(variant)
                .small()
                .accessibility_label(title)
                .tooltip(tip)
                .disabled(reason.is_some())
                .on_click(cx.listener(move |w, _, win, cx| {
                    if item == Item::FindText {
                        w.toggle_find(win, cx)
                    } else {
                        w.perform(item, win, cx)
                    }
                }))
        };
        div()
            .flex()
            .items_center()
            .justify_end()
            .when(!self.files.is_empty(), |d| d.flex_1().min_w_0())
            .when(self.files.is_empty(), |d| d.flex_shrink_0())
            .gap_1()
            .children(updates::render_update_action(cx))
            .when(!self.files.is_empty(), |d| {
                self.render_pinned_commands(d, variant, cx)
            })
            .when(!self.files.is_empty() && Item::EnterHost.available(), |d| {
                d.child(ConnectionButton::Window.render(cx.weak_entity(), cx))
            })
            .when(!self.files.is_empty() && Item::FindText.available(), |d| {
                let active = self.checked(Item::FindText, cx);
                d.child(
                    file_button("search.files", Item::FindText)
                        .icon(IconName::Search)
                        .selected(active)
                        .toggled(active),
                )
            })
            .when(!self.files.is_empty() && Item::Quick.available(), |d| {
                let active = self.checked(Item::Quick, cx);
                d.child(
                    file_button("window-quick-preview", Item::Quick)
                        .icon(assets::IconName::Eye)
                        .selected(active)
                        .toggled(active),
                )
            })
            .when(Item::Transfers.available(), |d| {
                d.child(self.operations_button(cx).occlude().custom(variant))
            })
            .child(
                Button::new(settings)
                    .occlude()
                    .custom(variant)
                    .small()
                    .icon(assets::IconName::Settings)
                    .accessibility_label(label("menu.settings"))
                    .tooltip(format!(
                        "{}  {}",
                        label("menu.settings"),
                        itinavis::shortcut("Ctrl+,")
                    ))
                    .on_click(cx.listener(|w, _, win, cx| w.preferences(win, cx))),
            )
            .child(
                Button::new("window-new")
                    .occlude()
                    .custom(variant)
                    .small()
                    .compact()
                    .icon(assets::IconName::CopyPlus)
                    .when(!narrow, |b| b.label(title.clone()))
                    .accessibility_label(title.clone())
                    .tooltip(format!("{title}  {}", itinavis::shortcut("Ctrl+Alt+N")))
                    .on_click(cx.listener(|w, _, win, cx| w.new_window(None, win, cx))),
            )
    }

    pub(super) fn menu_bar(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let width = win.viewport_size().width;
        if cx.platform_info().is_mac() {
            let row = div()
                .flex()
                .items_center()
                .justify_end()
                .pr_1()
                .child(self.window_actions(width < win.rem_size() * 52., cx));
            return self.title_row(row, win, cx);
        }
        let width = if crate::administrator::active() {
            width - win.rem_size() * 7.
        } else {
            width
        };
        let narrow = width < win.rem_size() * 70.;
        let tight = width < win.rem_size() * 52.;
        let (ink, hover, active) = menu_button_colors(cx.theme());
        let trigger = ButtonCustomVariant::new(cx)
            .foreground(ink)
            .hover(hover)
            .active(active);
        let menus = MENUS
            .iter()
            .enumerate()
            .filter(|(i, _)| self.settings.bars.has_menu_button(*i));
        let row = div()
            .id("main-menu")
            .role(Role::MenuBar)
            // PopupMenu handles entering and leaving a submenu before it passes
            // unused arrow actions up to the menu bar.
            .on_action(
                cx.listener(|w, _: &gpui_kit::base::actions::SelectLeft, win, cx| {
                    if let Some(menu) = &w.menus.popup {
                        w.adjacent_menu(menu.index, false, win, cx);
                    }
                }),
            )
            .on_action(
                cx.listener(|w, _: &gpui_kit::base::actions::SelectRight, win, cx| {
                    if let Some(menu) = &w.menus.popup {
                        w.adjacent_menu(menu.index, true, win, cx);
                    }
                }),
            )
            .flex()
            .items_center()
            .h_7()
            .flex_shrink_0()
            .px_1()
            .bg(cx.theme().title_bar)
            .children(menus.map(|(i, menu)| {
                let (caption, id) = (menu.title, menu.id);
                let open = self.menus.popup.as_ref().filter(|m| m.index == i);
                div()
                    .id(("menu-tab", i))
                    .occlude()
                    .relative()
                    .child(
                        Button::new(id)
                            .custom(trigger)
                            .compact()
                            .small()
                            .when(narrow, |b| b.xsmall())
                            .when(tight, |b| b.px_0p5())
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
                                .child(menu_panel(&m.menu, Anchor::TopLeft, m.animate)),
                        ))
                    })
            }))
            .child(div().min_w_1());
        if width < win.rem_size() * 64. && updates::has_update_action(cx) {
            let actions = div()
                .flex()
                .justify_end()
                .items_center()
                .pr_1()
                .child(self.window_actions(true, cx));
            return div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w_full()
                .child(self.title_row(actions, win, cx))
                .child(row.w_full())
                .into_any_element();
        }
        let row = row.child(self.window_actions(narrow, cx));
        // Keep the full menu and its actions together when the elevation
        // badge and native window controls leave too little caption space.
        if tight && crate::administrator::active() {
            return div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w_full()
                .child(self.title_row(div(), win, cx))
                .child(row.w_full())
                .into_any_element();
        }
        self.title_row(div().flex().min_w_0().child(row.w_full()), win, cx)
    }
}
