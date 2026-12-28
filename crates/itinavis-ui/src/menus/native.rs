//! macOS owns a single menu bar shared by all windows. Keep commands free
//! of window handles so GPUI dispatches them to the currently focused window.
use super::{Bars, Item, MENUS, MenuRow};
use crate::actions::{MinimizeWindow, QuitItinavis};
use crate::{Workspace, label, remote::PasswordEntry, tabs::Content};
use gpui_kit::{component::WindowExt, *};
use itinavis_files_ui::FileDesign;

#[cfg(target_os = "macos")]
mod appkit;
#[cfg(target_os = "macos")]
use appkit::Items;
#[cfg(not(target_os = "macos"))]
mod gpui;
#[cfg(not(target_os = "macos"))]
use gpui::Items;

trait MenuItems {
    fn collect(cx: &App, legacy: bool) -> Self;
    fn update(&self, workspace: &Workspace, win: &Window, dialog: bool, cx: &App);
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = itinavis, no_json)]
pub(super) enum NativeCommand {
    Builtin(Item),
    Password(PasswordEntry),
    Launcher(MenuRow),
    Addon(&'static str),
    Design(Option<FileDesign>),
    Tab(Content),
}

impl NativeCommand {
    fn enabled(&self, w: &Workspace, cx: &App) -> bool {
        match self {
            Self::Builtin(item) => w.reason(*item, cx).is_none(),
            Self::Password(_) => w.reason(Item::ChangePassword, cx).is_none(),
            Self::Design(_) => w.reason(Item::Design, cx).is_none(),
            Self::Tab(_) => w.reason(Item::New, cx).is_none(),
            Self::Launcher(row) => {
                row.launcher(&w.settings.bars).is_some()
                    && w.files
                        .get(&w.active)
                        .is_some_and(|s| !s.pane.read(cx).folder().source.is_remote())
            }
            Self::Addon(id) => itinavis_plugins::registry()
                .addons()
                .iter()
                .any(|addon| addon.id == *id && addon.can_launch() && w.addon_ready(addon, cx)),
        }
    }

    fn checked(&self, w: &Workspace, cx: &App) -> bool {
        match self {
            Self::Builtin(item) => w.checked(*item, cx),
            Self::Design(design) => w
                .files
                .get(&w.active)
                .is_some_and(|slot| slot.pane.read(cx).design_override() == *design),
            _ => false,
        }
    }

    fn entry(self, title: String, w: &Workspace, cx: &App) -> MenuItem {
        let checked = self.checked(w, cx);
        let enabled = self.enabled(w, cx);
        MenuItem::action(title, self)
            .checked(checked)
            .disabled(!enabled)
    }
}

struct InstalledMenu {
    language: String,
    bars: Bars,
    legacy: bool,
    tabs: Vec<Content>,
    account_revision: u64,
    items: Items,
}
impl Global for InstalledMenu {}

pub(crate) fn bind_native_commands(cx: &mut App) {
    cx.on_action(|command: &NativeCommand, cx| {
        // A system menu can take focus away from the view that opened it.
        // Resolve its window at dispatch, before deferring the update.
        let Some(window) = cx
            .active_window()
            .or_else(|| cx.window_stack()?.into_iter().next())
        else {
            return;
        };
        let command = command.clone();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, win, cx| {
                let owner = Workspace::workspaces(cx).find(|w| w.read(cx).handle == window);
                if let Some(owner) = owner {
                    owner.update(cx, |w, cx| w.native_command(&command, win, cx));
                }
            });
        });
    });
}

impl Workspace {
    fn native_command(
        &mut self,
        command: &NativeCommand,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if win.has_active_dialog(cx) || !command.enabled(self, cx) {
            return;
        }
        match command {
            NativeCommand::Builtin(item) => self.perform(*item, win, cx),
            NativeCommand::Password(entry) => entry.edit(win, cx),
            NativeCommand::Design(design) => {
                self.update_pane(cx, |p, cx| p.set_design(*design, cx))
            }
            NativeCommand::Tab(content) => {
                if self
                    .tab_contents(self.active, cx)
                    .into_iter()
                    .flatten()
                    .any(|(c, _, _)| c == *content)
                {
                    self.create_view(self.active, *content, None, win, cx);
                }
            }
            NativeCommand::Launcher(row) => {
                if let Some(launcher) = row.launcher(&self.settings.bars) {
                    self.confirm_run(launcher.clone(), win, cx);
                }
            }
            NativeCommand::Addon(id) => self.run_addon(id, win, cx),
        }
    }

    fn native_row(&self, row: MenuRow, cx: &App) -> MenuItem {
        let title = row.title();
        match row.item() {
            Some(Item::ChangePassword) => {
                let accounts = PasswordEntry::list();
                if accounts.is_empty() {
                    return NativeCommand::Builtin(Item::ChangePassword).entry(title, self, cx);
                }
                let choices = accounts.into_iter().map(|account| {
                    let name = account.title();
                    NativeCommand::Password(account).entry(name, self, cx)
                });
                MenuItem::submenu(Menu::new(title).items(choices))
            }
            Some(Item::New) => {
                let choices = self
                    .tab_contents(self.active, cx)
                    .into_iter()
                    .map(|choice| match choice {
                        Some((content, key, _)) => {
                            NativeCommand::Tab(content).entry(label(key), self, cx)
                        }
                        None => MenuItem::separator(),
                    });
                MenuItem::submenu(Menu::new(title).items(choices))
            }
            Some(Item::Design) => {
                let mut entries = FileDesign::ALL
                    .into_iter()
                    .map(|design| {
                        NativeCommand::Design(Some(design)).entry(
                            label(design.label_key()),
                            self,
                            cx,
                        )
                    })
                    .collect::<Vec<_>>();
                entries.push(MenuItem::separator());
                entries.push(NativeCommand::Design(None).entry(
                    label("files.style.default"),
                    self,
                    cx,
                ));
                entries.push(NativeCommand::Builtin(Item::Design).entry(
                    label("files.style.preferences"),
                    self,
                    cx,
                ));
                MenuItem::submenu(Menu::new(title).items(entries))
            }
            Some(item) => NativeCommand::Builtin(item).entry(title, self, cx),
            None => NativeCommand::Launcher(row).entry(title, self, cx),
        }
    }

    fn native_entries(&self, index: usize, rows: Vec<MenuRow>, cx: &App) -> Vec<MenuItem> {
        let menu = &MENUS[index];
        let mut entries = Vec::new();
        if menu.id == "window-menu" {
            entries.push(MenuItem::action(label("window.minimize"), MinimizeWindow));
        }
        let mut last = None;
        for row in rows {
            let group = menu.group(&row);
            if last != Some(group) && !entries.is_empty() {
                entries.push(MenuItem::separator());
            }
            last = Some(group);
            entries.push(self.native_row(row, cx));
        }
        for (i, addon) in menu.addons().enumerate() {
            if i == 0 && !entries.is_empty() {
                entries.push(MenuItem::separator());
            }
            entries.push(NativeCommand::Addon(&addon.id).entry(
                addon.name(self.settings.language).to_owned(),
                self,
                cx,
            ));
        }
        entries
    }

    fn native_menus(&self, cx: &App) -> Vec<Menu> {
        let bars = &self.settings.bars;
        let mut info = Vec::new();
        let mut settings = Vec::new();
        let mut menus = Vec::new();
        for (index, menu) in MENUS.iter().enumerate() {
            if menu.id == "config-menu" {
                settings = self.native_entries(index, bars.visible_menu(index), cx);
                continue;
            }
            if menu.parent().is_some() {
                continue;
            }
            let mut rows = bars.visible_menu(index);
            // Move the existing rows, including their visibility and ordering,
            // into the application menu instead of installing duplicate actions.
            if menu.id == "help-menu" {
                let (app_rows, help_rows): (Vec<_>, _) = rows
                    .into_iter()
                    .partition(|row| matches!(row.item(), Some(Item::About | Item::CheckUpdates)));
                info.extend(app_rows.into_iter().map(|row| self.native_row(row, cx)));
                rows = help_rows;
            }
            let mut entries = self.native_entries(index, rows, cx);
            let mut separate = !entries.is_empty();
            for child in menu.submenus() {
                let group = &MENUS[child];
                if group.id == "config-menu" {
                    continue;
                }
                let items = self.native_entries(child, bars.visible_menu(child), cx);
                if items.is_empty() {
                    continue;
                }
                if separate {
                    entries.push(MenuItem::separator());
                    separate = false;
                }
                entries.push(MenuItem::submenu(
                    Menu::new(label(group.title)).items(items),
                ));
            }
            if !entries.is_empty() {
                menus.push(Menu::new(label(menu.title)).items(entries));
            }
        }
        let mut application = info;
        if !application.is_empty() && !settings.is_empty() {
            application.push(MenuItem::separator());
        }
        application.extend(settings);
        if !application.is_empty() {
            application.push(MenuItem::separator());
        }
        application.push(MenuItem::action(label("menu.quit"), QuitItinavis));
        menus.insert(0, Menu::new("Itinavis").items(application));
        menus
    }

    pub(crate) fn sync_native_menu(&self, win: &mut Window, cx: &mut Context<Self>) {
        if cx
            .active_window()
            .is_some_and(|active| active != self.handle)
        {
            return;
        }
        let language = gpui_kit::component::locale();
        let tabs = self
            .tab_contents(self.active, cx)
            .into_iter()
            .flatten()
            .map(|(c, _, _)| c)
            .collect::<Vec<_>>();
        let legacy = self.settings.legacy_pane_keys;
        // GPUI retains action tags for installed menus. Rebuild only when
        // their structure changes, updating state in place on selection changes.
        if cx.try_global::<InstalledMenu>().is_none_or(|menu| {
            menu.language != *language
                || menu.bars != self.settings.bars
                || menu.legacy != legacy
                || menu.tabs != tabs
                || menu.account_revision != PasswordEntry::revision(cx)
        }) {
            cx.set_menus(self.native_menus(cx));
            cx.set_global(InstalledMenu {
                language: language.to_string(),
                bars: self.settings.bars.clone(),
                legacy,
                tabs,
                account_revision: PasswordEntry::revision(cx),
                items: Items::collect(cx, legacy),
            });
        }
        let dialog = win.has_active_dialog(cx);
        cx.global::<InstalledMenu>()
            .items
            .update(self, win, dialog, cx);
    }
}
