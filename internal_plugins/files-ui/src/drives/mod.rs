//! Device availability is shared, but every pane remembers its own directories.
use super::*;
use gpui_kit::component::menu::PopupMenu;
use itinavis_files::drives::{Drive, DriveKind};
use std::collections::HashMap;

mod catalog;
mod computer;
mod header;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
mod popup;
pub use computer::{DriveStyle, system_places};
#[cfg(windows)]
mod pinned;
mod places;
#[cfg(windows)]
pub(crate) mod shell;
mod status;
#[cfg(test)]
mod tests;

use catalog::Catalog;
pub(super) use status::MarkedSize;

fn trash_title() -> String {
    label(if cfg!(windows) {
        "drives.recycle_bin"
    } else {
        "drives.trash"
    })
}

#[derive(Clone)]
pub(super) enum DriveTarget {
    Volume(PathBuf),
    Computer,
    Trash,
}

// macOS exposes a short BSD identifier even for the startup volume, whose
// mount point is just "/". Keep the mount path for all file operations.
fn mac_disk_id(device: Option<&Path>) -> Option<&str> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let id = device?.file_name()?.to_str()?;
    id.starts_with("disk").then_some(id)
}

#[cfg(windows)]
pub(super) fn is_share(root: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(root.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
}

pub(super) struct Drives {
    monitor: Option<(Entity<Catalog>, Subscription)>,
    items: Vec<Drive>,
    server: Option<String>,
    last: HashMap<PathBuf, PathBuf>,
    popup: Option<DriveMenu>,
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    desktop: Option<(Point<Pixels>, Entity<PopupMenu>, Subscription)>,
    #[cfg(any(target_os = "macos", target_os = "linux", test))]
    removing: HashSet<PathBuf>,
    removal_error: Option<(Drive, String)>,
    actions: Option<(HeaderMenu, Entity<PopupMenu>, Subscription)>,
    place: usize,
    bar_scroll: ScrollHandle,
    bar_hovered: bool,
    place_scroll: UniformListScrollHandle,
    sidebar_scroll: UniformListScrollHandle,
}

struct DriveMenu {
    menu: Entity<PopupMenu>,
    _dismiss: Subscription,
    _refresh: Option<Subscription>,
}

impl Drives {
    fn picker_id(&self) -> Option<EntityId> {
        self.popup.as_ref().map(|picker| picker.menu.entity_id())
    }

    pub fn new(location: &Location, cx: &mut Context<FilePane>) -> Self {
        let remote = location.source.is_remote();
        let mut state = Self {
            monitor: None,
            items: Vec::new(),
            server: remote.then(|| String::from("SFTP")),
            last: HashMap::new(),
            popup: None,
            #[cfg(any(target_os = "linux", target_os = "macos", test))]
            desktop: None,
            #[cfg(any(target_os = "macos", target_os = "linux", test))]
            removing: HashSet::new(),
            removal_error: None,
            actions: None,
            place: 0,
            bar_scroll: ScrollHandle::default(),
            bar_hovered: false,
            place_scroll: UniformListScrollHandle::default(),
            sidebar_scroll: UniformListScrollHandle::default(),
        };
        if remote {
            state.items.push(Drive::new("/", DriveKind::Network));
            if location.path.parent().is_some() {
                state
                    .items
                    .push(Drive::new(&location.path, DriveKind::Network));
            }
        } else {
            let catalog = Catalog::shared(cx);
            state.items.clone_from(&catalog.read(cx).drives);
            let sub = cx.observe(&catalog, |pane, catalog, cx| {
                let path = (!pane.history.is_empty()
                    && pane.folder.source.archive_file().is_none())
                .then_some(pane.folder.path.as_path());
                pane.drives.update(&catalog.read(cx).drives, path);
                cx.notify();
            });
            state.monitor = Some((catalog, sub));
        }
        state
    }

    fn update(&mut self, items: &[Drive], path: Option<&Path>) {
        if let Some((drive, _)) = &self.removal_error
            && !items.iter().any(|d| catalog::same_mount(d, drive))
        {
            self.removal_error = None;
        }
        // A vanished mount must not overwrite the enclosing drive's saved folder.
        let previous = path
            .and_then(|path| self.current(path))
            .map(|d| d.root.clone());
        items.clone_into(&mut self.items);
        if let Some(path) = path
            && let Some(drive) = self.current(path)
            && previous.is_none_or(|old| drive.root != old && drive.root.starts_with(old))
        {
            self.remember(path);
        }
    }

    pub(super) fn removal_message(&self) -> Option<String> {
        let (drive, message) = self.removal_error.as_ref()?;
        Some(format!("{message} · {}", drive.root.display()))
    }

    #[cfg(any(target_os = "macos", target_os = "linux", test))]
    fn finish_removal(&mut self, drive: Drive, result: Result<(), String>) {
        self.removing.remove(&drive.root);
        if let Err(message) = result {
            self.removal_error = Some((drive, message));
        } else if let Some((failed, _)) = &self.removal_error
            && catalog::same_mount(failed, &drive)
        {
            self.removal_error = None;
        }
    }

    pub(super) fn current(&self, path: &Path) -> Option<&Drive> {
        self.items
            .iter()
            .filter(|drive| path.starts_with(&drive.root))
            .max_by_key(|drive| drive.root.components().count())
    }

    pub fn root<'a>(&'a self, path: &'a Path) -> &'a Path {
        if self.server.is_none()
            && let Some(drive) = self.current(path)
        {
            return &drive.root;
        }
        path.ancestors().last().unwrap_or(path)
    }

    pub fn remember(&mut self, path: &Path) {
        if self.server.is_none() && !self.items.is_empty() {
            let root = self.root(path).to_owned();
            self.last.insert(root, path.to_owned());
        }
    }

    fn destination(&self, root: &Path, always_root: bool) -> PathBuf {
        if !always_root && let Some(last) = self.last.get(root) {
            return last.clone();
        }
        root.to_owned()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeaderMenu {
    Favorites,
    Space,
}

impl FilePane {
    pub fn show_favorites(
        &mut self,
        menu: Entity<PopupMenu>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_header_menu(HeaderMenu::Favorites, menu, win, cx);
    }

    pub(crate) fn has_header_menu(&self) -> bool {
        self.drives.actions.is_some()
    }

    pub(crate) fn show_header_menu(
        &mut self,
        kind: HeaderMenu,
        menu: Entity<PopupMenu>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismiss = cx.subscribe(&menu, |p, menu, _: &DismissEvent, cx| {
            if p.drives
                .actions
                .as_ref()
                .is_some_and(|(_, shown, _)| shown == &menu)
            {
                p.drives.actions = None;
                cx.notify();
            }
        });
        menu.focus_handle(cx).focus(win, cx);
        self.drives.actions = Some((kind, menu, dismiss));
        cx.notify();
    }

    pub(crate) fn remember_drive(&mut self, cx: &mut Context<Self>) {
        if self.folder.source.archive_file().is_some() {
            return;
        }
        let path = &self.folder.path;
        #[cfg(windows)]
        if let Some((catalog, _)) = &self.drives.monitor
            && let Some(root) = path.ancestors().last()
            && is_share(root)
        {
            catalog.update(cx, |catalog, cx| catalog.add_share(root, cx));
        }
        #[cfg(not(windows))]
        let _ = cx;
        self.drives.remember(path);
    }

    /// Set the public display name of this SFTP connection. No local probes run for SFTP.
    pub fn set_server_name(&mut self, name: String, cx: &mut Context<Self>) {
        if self.drives.server.is_some() && !name.is_empty() {
            self.drives.server = Some(if self.folder.source.is_elevated() {
                format!("SUDO · {name}")
            } else {
                name
            });
            cx.notify();
        }
    }

    fn switch_drive(&mut self, root: &Path, cx: &mut Context<Self>) {
        cx.emit(PaneEvent::Activate);
        let target = self.drives.destination(root, self.options.always_root);
        self.go_to_host(target, cx);
    }

    fn drive_context<T: InteractiveElement>(
        mut row: T,
        owner: WeakEntity<Self>,
        target: DriveTarget,
    ) -> T {
        if !cfg!(windows) && !matches!(target, DriveTarget::Volume(_)) {
            return row;
        }
        // Wait for a complete secondary click on the same element. Opening
        // a native menu on press lets the triggering release dismiss it.
        row.interactivity().on_aux_click(move |event, win, cx| {
            if !matches!(event, ClickEvent::Mouse(click) if click.up.button == MouseButton::Right) {
                return;
            }
            cx.stop_propagation();
            let _ = owner.update(cx, |pane, cx| pane.open_drive_menu(&target, win, cx));
        });
        row
    }

    fn open_drive_menu(&mut self, target: &DriveTarget, win: &mut Window, cx: &mut Context<Self>) {
        if self.drives.monitor.is_none()
            || matches!(target, DriveTarget::Volume(root) if !self.drives.items.iter().any(|d| d.root == *root))
        {
            return;
        }
        #[cfg(windows)]
        self.show_drive_context(target, win, cx);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let DriveTarget::Volume(root) = target {
            self.show_drive_context(root, win, cx);
        }
    }

    // A native command may finish after another picker has opened.
    fn close_drive_picker(&mut self, picker: Option<EntityId>, cx: &mut Context<Self>) {
        if picker.is_some() && self.drives.picker_id() == picker {
            self.drives.popup = None;
            cx.emit(PaneEvent::FocusList);
            cx.notify();
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux", test))]
    fn remove_volume(
        &mut self,
        drive: Drive,
        action: impl FnOnce(&Drive) -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.drives.monitor.is_none()
            || drive.root.parent().is_none()
            || !self
                .drives
                .items
                .iter()
                .any(|d| catalog::same_mount(d, &drive))
            || !self.drives.removing.insert(drive.root.clone())
        {
            return;
        }
        let job = cx.background_spawn(async move {
            // An unmounted device may already have been replaced at this path.
            let result = if itinavis_files::drives::list()
                .is_ok_and(|items| items.iter().any(|d| catalog::same_mount(d, &drive)))
            {
                action(&drive)
            } else {
                Err(label("drives.disconnected"))
            };
            (drive, result)
        });
        cx.spawn(async move |owner, cx| {
            let (drive, result) = job.await;
            let _ = owner.update(cx, |pane, cx| {
                let removed = result.is_ok();
                pane.drives.finish_removal(drive, result);
                if removed {
                    pane.refresh_computer(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    #[cfg(windows)]
    fn show_drive_context(&mut self, target: &DriveTarget, win: &Window, cx: &mut Context<Self>) {
        let Some((catalog, _)) = &self.drives.monitor else {
            return;
        };
        let Some(show) = context::windows::prepare_drive(target, win, cx.theme().is_dark()) else {
            let title = match target {
                DriveTarget::Volume(root) => root.display().to_string(),
                DriveTarget::Computer => label("drives.all"),
                DriveTarget::Trash => trash_title(),
            };
            self.error = Some(format!("{} · {title}", label("drives.menu_error")));
            cx.notify();
            return;
        };
        // Keep the picker and its focus alive underneath the Shell. Esc only
        // cancels the native menu. A command closes the originating picker.
        let picker = self.drives.picker_id();
        let catalog = catalog.downgrade();
        cx.spawn(async move |owner, cx| {
            if show.await {
                let _ = catalog.update(cx, |catalog, cx| catalog.refresh(true, cx));
                let _ = owner.update(cx, |pane, cx| {
                    pane.close_drive_picker(picker, cx);
                });
            }
        })
        .detach();
    }

    fn drive_item(
        &self,
        index: usize,
        drive: &Drive,
        owner: Option<WeakEntity<Self>>,
        cx: &App,
    ) -> PopupMenuItem {
        let title = self.drive_title(drive, cx);
        let image = self.drive_image(drive, cx);
        let context = owner.map(|owner| (owner, DriveTarget::Volume(drive.root.clone())));
        // Keep the checkmark slot free. Native volume images are raster
        // icons and cannot go through PopupMenuItem's SVG-only icon slot.
        PopupMenuItem::element({
            let title = title.clone();
            move |_, _| {
                let row = div()
                    .id(("drive-menu-entry", index))
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id(("drive-menu-icon", index))
                            .test_support()
                            .size_4()
                            .flex_none()
                            .child(image.render()),
                    )
                    .child(div().min_w_0().truncate().child(title.clone()));
                if let Some((owner, target)) = &context {
                    return Self::drive_context(
                        row.flex_grow_1().self_stretch(),
                        owner.clone(),
                        target.clone(),
                    );
                }
                row
            }
        })
        .accessibility_label(title)
    }

    fn special_drive_item(
        title: String,
        icon: assets::IconName,
        owner: WeakEntity<Self>,
        target: DriveTarget,
    ) -> PopupMenuItem {
        let caption = title.clone();
        PopupMenuItem::element(move |_, _| {
            let row = div()
                .id("special-drive-entry")
                .flex()
                .flex_grow_1()
                .self_stretch()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(Icon::new(icon).small())
                .child(caption.clone());
            Self::drive_context(row, owner.clone(), target.clone())
        })
        .accessibility_label(title)
    }

    pub(crate) fn search_roots(&self, cx: &App) -> Vec<(PopupMenuItem, String)> {
        self.drives
            .items
            .iter()
            .enumerate()
            .map(|(index, drive)| {
                (
                    self.drive_item(index, drive, None, cx),
                    self.path_label(&drive.root).to_string(),
                )
            })
            .collect()
    }

    /// The same menu is used by the selector and by the pane shortcuts.
    pub fn drive_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PaneEvent::Activate);
        let owner = cx.weak_entity();
        let previous = window.focused(cx);
        let menu = PopupMenu::build(window, cx, |mut menu, _, cx| {
            menu = menu
                .accessibility_label(label("drives.choose"))
                .scrollable(true);
            if let Some(focus) = previous {
                menu = menu.action_context(focus);
            }
            self.drive_items(menu, owner, cx)
        });
        let dismiss = cx.subscribe(&menu, |pane, _, _: &DismissEvent, cx| {
            pane.drives.popup = None;
            cx.notify();
        });
        let refresh = self.drives.monitor.as_ref().map(|(catalog, _)| {
            cx.observe_in(catalog, window, |pane, _, window, cx| {
                if let Some(popup) = &pane.drives.popup {
                    let owner = cx.weak_entity();
                    popup.menu.update(cx, |menu, cx| {
                        menu.rebuild(window, cx, |menu, _, cx| pane.drive_items(menu, owner, cx));
                    });
                }
            })
        });
        menu.focus_handle(cx).focus(window, cx);
        self.drives.popup = Some(DriveMenu {
            menu,
            _dismiss: dismiss,
            _refresh: refresh,
        });
        cx.notify();
    }

    fn drive_items(&self, mut menu: PopupMenu, owner: WeakEntity<FilePane>, cx: &App) -> PopupMenu {
        let current = self
            .drives
            .current(&self.displayed_folder().host_entry().path);
        if let Some(server) = &self.drives.server {
            menu = menu.label(server.clone());
        } else {
            let owner = owner.clone();
            menu = menu
                .item(
                    Self::special_drive_item(
                        label("drives.all"),
                        assets::IconName::Monitor,
                        owner.clone(),
                        DriveTarget::Computer,
                    )
                    .checked(self.is_computer())
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, FilePane::show_computer);
                    }),
                )
                .separator();
        }
        for (index, drive) in self.drives.items.iter().enumerate() {
            let owner = owner.clone();
            let root = drive.root.clone();
            let context = self.drives.server.is_none().then(|| owner.clone());
            menu = menu.item(
                self.drive_item(index, drive, context, cx)
                    .checked(current == Some(drive))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |pane, cx| pane.switch_drive(&root, cx));
                    }),
            );
        }
        if let Some((catalog, _)) = &self.drives.monitor {
            let catalog = catalog.clone();
            menu = menu
                .separator()
                .item(
                    Self::special_drive_item(
                        trash_title(),
                        assets::IconName::Trash,
                        owner.clone(),
                        DriveTarget::Trash,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |_, cx| cx.emit(PaneEvent::OpenTrash));
                    }),
                )
                .item(
                    PopupMenuItem::new(label("drives.refresh"))
                        .icon(IconName::RefreshCw)
                        .on_click(move |_, _, cx| {
                            catalog.update(cx, |catalog, cx| catalog.refresh(true, cx));
                        }),
                );
        }
        menu
    }
}
