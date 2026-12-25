//! An overview is a navigation destination, never a writable file source.
use super::*;
use gpui_kit::component::{
    WindowExt, input::InputState, progress::Progress, scroll::ScrollableElement,
};
use itinavis_files::drives::Space;
use itinavis_ui_components::Input;

fn drive_usage(space: Space) -> Option<(Space, f32)> {
    if space.total == 0 {
        return None;
    }
    let used = space.total.checked_sub(space.available)?;
    Some((space, (used as f64 / space.total as f64 * 100.) as f32))
}

#[derive(Default)]
pub(super) struct Volume {
    pub id: String,
    pub icon: Option<Arc<RenderImage>>,
    pub ejectable: bool,
}

#[derive(Clone)]
pub(super) enum DriveImage {
    System(Arc<RenderImage>),
    Icon(assets::IconName),
}

impl DriveImage {
    pub(super) fn render(&self) -> AnyElement {
        match self {
            Self::System(image) => img(image.clone()).size_4().flex_none().into_any_element(),
            Self::Icon(icon) => Icon::new(*icon).small().into_any_element(),
        }
    }
}

impl Volume {
    pub fn probe(drive: &Drive) -> Self {
        #[cfg(windows)]
        {
            super::shell::probe(drive)
        }
        #[cfg(target_os = "macos")]
        {
            Self {
                ejectable: super::macos::ejectable(drive),
                ..Self::default()
            }
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = drive;
            Self::default()
        }
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.id == other.id
            && self.ejectable == other.ejectable
            && self.icon.as_ref().and_then(|i| i.as_bytes(0))
                == other.icon.as_ref().and_then(|i| i.as_bytes(0))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DriveStyle {
    name: String,
    icon: Option<String>,
}

const ICONS: [(&str, &str, assets::IconName); 5] = [
    ("drive_local", "drives.local", assets::IconName::HardDrive),
    ("drive_removable", "drives.removable", assets::IconName::Usb),
    ("drive_network", "drives.network", assets::IconName::Network),
    ("drive_cloud", "drives.cloud", assets::IconName::Cloud),
    ("drive_optical", "drives.optical", assets::IconName::Disc),
];

enum ComputerItem<'a> {
    Volume(&'a Drive),
    Trash,
    Directory(&'static str, &'a Path),
    Pinned(&'a Path),
}

impl ComputerItem<'_> {
    fn menu_target(&self) -> Option<DriveTarget> {
        match self {
            Self::Volume(drive) => Some(DriveTarget::Volume(drive.root.clone())),
            Self::Trash => Some(DriveTarget::Trash),
            _ => None,
        }
    }
}

/// Native folder shortcuts. Run this lookup on a background executor.
pub fn system_places() -> Vec<(&'static str, PathBuf)> {
    let mut seen = HashSet::new();
    [
        ("places.home", dirs::home_dir()),
        ("places.desktop", dirs::desktop_dir()),
        ("places.downloads", dirs::download_dir()),
        ("places.documents", dirs::document_dir()),
        ("places.pictures", dirs::picture_dir()),
        ("places.music", dirs::audio_dir()),
        ("places.video", dirs::video_dir()),
        ("places.temp", Some(std::env::temp_dir())),
    ]
    .into_iter()
    .filter_map(|(key, path)| {
        let path = path?;
        (path.is_absolute() && seen.insert(path.clone())).then_some((key, path))
    })
    .collect()
}

impl FilePane {
    pub fn is_computer(&self) -> bool {
        self.history
            .get(self.history_ix)
            .is_some_and(|visit| visit.computer)
    }

    pub fn show_computer(&mut self, cx: &mut Context<Self>) {
        if self.is_computer() {
            return;
        }
        self.enter_computer(None, cx);
    }

    pub(crate) fn enter_computer(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        if self.folder.host_entry().source.is_remote() {
            return;
        }
        if self.path_locked {
            self.error = Some(label("tabs.status.path_locked"));
            cx.notify();
            return;
        }
        self.load = None;
        self.retry = None;
        self.branch = None;
        self.error = None;
        self.map = None;
        self.finish_address(cx);
        let cursor = self.current().map(|e| e.path.clone());
        if let Some(current) = self.history.get_mut(self.history_ix) {
            current.cursor = cursor;
        }
        if self.folder.source.archive_file().is_some() {
            self.reset_provider();
            self.folder = self.folder.host_folder();
            self.entries.clear();
            self.hidden.clear();
            self.marked.clear();
            self.selected = None;
        }
        self.history_ix = ix.unwrap_or_else(|| {
            self.push_visit(Visit {
                folder: self.folder.clone(),
                cursor: None,
                computer: true,
            })
        });
        let root = self.drives.root(&self.folder.path);
        self.drives.place = self
            .drives
            .items
            .iter()
            .position(|d| d.root == root)
            .unwrap_or_default();
        self.step_computer(0, cx);
        cx.emit(PaneEvent::Selection);
    }

    pub(crate) fn refresh_computer(&self, cx: &mut Context<Self>) {
        if let Some((catalog, _)) = &self.drives.monitor {
            catalog.update(cx, |catalog, cx| catalog.refresh(true, cx));
        }
    }

    fn catalog<'a>(&'a self, cx: &'a App) -> Option<&'a Catalog> {
        self.drives
            .monitor
            .as_ref()
            .map(|(catalog, _)| catalog.read(cx))
    }

    pub fn system_places<'a>(&'a self, cx: &'a App) -> &'a [(&'static str, PathBuf)] {
        self.catalog(cx).map_or(&[], |c| c.places.as_slice())
    }

    pub fn pinned_places<'a>(&'a self, cx: &'a App) -> &'a [PathBuf] {
        self.catalog(cx).map_or(&[], |c| c.pinned.as_slice())
    }

    fn place_count(&self, cx: &App) -> usize {
        self.drives.items.len()
            + usize::from(self.drives.monitor.is_some())
            + self.system_places(cx).len()
            + self.pinned_places(cx).len()
    }

    fn computer_item<'a>(&'a self, ix: usize, cx: &'a App) -> Option<ComputerItem<'a>> {
        if let Some(drive) = self.drives.items.get(ix) {
            return Some(ComputerItem::Volume(drive));
        }
        let mut ix = ix - self.drives.items.len();
        if self.drives.monitor.is_some() {
            if ix == 0 {
                return Some(ComputerItem::Trash);
            }
            ix -= 1;
        }
        if let Some((key, path)) = self.system_places(cx).get(ix) {
            return Some(ComputerItem::Directory(key, path));
        }
        self.pinned_places(cx)
            .get(ix - self.system_places(cx).len())
            .map(|path| ComputerItem::Pinned(path))
    }

    pub(crate) fn computer_context(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self
            .computer_item(self.drives.place, cx)
            .and_then(|item| item.menu_target())
        {
            self.open_drive_menu(&target, win, cx);
        }
    }

    pub(crate) fn step_computer(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.drives.place = self
            .drives
            .place
            .saturating_add_signed(delta)
            .min(self.place_count(cx).saturating_sub(1));
        self.drives
            .place_scroll
            .scroll_to_item(self.drives.place, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(crate) fn open_place(&mut self, cx: &mut Context<Self>) {
        match self.computer_item(self.drives.place, cx) {
            Some(ComputerItem::Volume(drive)) => self.go_to(drive.root.clone(), cx),
            Some(ComputerItem::Trash) => cx.emit(PaneEvent::OpenTrash),
            Some(ComputerItem::Directory(_, path) | ComputerItem::Pinned(path)) => {
                self.go_to(path.to_owned(), cx)
            }
            None => {}
        }
    }

    fn drive_key(&self, drive: &Drive, cx: &App) -> String {
        if let Some(volume) = self.catalog(cx).and_then(|c| c.extras.get(&drive.root))
            && !volume.id.is_empty()
        {
            return volume.id.clone();
        }
        // macOS previously stored personal names and icons with an empty
        // volume label. Keep the same key before and after the async probe.
        let label = if mac_disk_id(drive.device.as_deref()).is_some() {
            ""
        } else {
            &drive.label
        };
        format!("{:?}|{}|{label}", drive.kind, drive.root.display())
    }

    pub(super) fn drive_name<'a>(&'a self, drive: &'a Drive, cx: &App) -> &'a str {
        let name = self
            .columns
            .drives
            .get(&self.drive_key(drive, cx))
            .map(|s| s.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&drive.label);
        if name.is_empty() && mac_disk_id(drive.device.as_deref()).is_some() {
            return drive
                .root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
        }
        name
    }

    pub(super) fn drive_caption(&self, drive: &Drive, cx: &App) -> SharedString {
        self.drive_caption_for(drive, self.options.drive_labels, cx)
    }

    pub(super) fn drive_caption_for(
        &self,
        drive: &Drive,
        style: DriveLabels,
        cx: &App,
    ) -> SharedString {
        if self.folder.source.is_remote() {
            return self.short_root(&drive.root);
        }
        let root = mac_disk_id(drive.device.as_deref())
            .map_or_else(|| self.short_root(&drive.root), |id| id.to_owned().into());
        if style == DriveLabels::Letter {
            return root;
        }
        let name = self.drive_name(drive, cx);
        if name.is_empty() {
            return root;
        }
        match style {
            DriveLabels::Letter => root,
            DriveLabels::LetterName => format!("{root} {name}").into(),
            DriveLabels::IconName => name.to_owned().into(),
        }
    }

    pub(super) fn drive_image(&self, drive: &Drive, cx: &App) -> DriveImage {
        let custom = self
            .columns
            .drives
            .get(&self.drive_key(drive, cx))
            .and_then(|s| s.icon.as_ref())
            .and_then(|id| {
                ICONS
                    .iter()
                    .find(|(key, _, _)| id == key)
                    .map(|(_, _, icon)| icon)
            });
        if custom.is_none()
            && let Some(image) = self
                .catalog(cx)
                .and_then(|c| c.extras.get(&drive.root))
                .and_then(|v| v.icon.clone())
        {
            return DriveImage::System(image);
        }
        DriveImage::Icon(
            custom
                .cloned()
                .unwrap_or_else(|| header::drive_icon(drive.kind)),
        )
    }

    fn drive_style(&self, drive: &Drive, win: &mut Window, cx: &mut Context<Self>) {
        let key = self.drive_key(drive, cx);
        let style = self.columns.drives.get(&key).cloned().unwrap_or_default();
        let name = cx.new(|cx| {
            InputState::new(win, cx)
                .default_value(style.name)
                .placeholder(drive.label.clone())
        });
        let target = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let field = name.clone();
            let key = key.clone();
            let target = target.clone();
            dialog
                .confirm()
                .title(label("drives.format.personal"))
                .footer(itinavis_ui_components::DialogButtons::new(
                    label("common.apply"),
                    label("common.cancel"),
                ))
                .child(
                    Input::new(&name)
                        .id("volume-name")
                        .aria_label(label("drives.format.custom_name")),
                )
                .child(div().text_xs().child(label("drives.format.custom_hint")))
                .on_ok(move |_, _, cx| {
                    let name = field.read(cx).value().trim().to_owned();
                    let _ = target.update(cx, |p, cx| {
                        p.columns.drives.entry(key.clone()).or_default().name = name;
                        p.commit_columns(cx);
                    });
                    true
                })
        });
    }

    fn edit_drive_button(&self, drive: &Drive, cx: &Context<Self>) -> impl IntoElement + use<> {
        use itinavis_ui_components::DropdownMenu;
        let key = self.drive_key(drive, cx);
        let drive = drive.clone();
        let owner = cx.weak_entity();
        Button::new("edit-volume")
            .small()
            .ghost()
            .icon(assets::IconName::Settings)
            .accessibility_label(label("drives.format.personal"))
            .tooltip(label("drives.format.personal"))
            .dropdown_menu(move |mut menu, _, _| {
                let target = owner.clone();
                let volume = drive.clone();
                menu = menu
                    .item(
                        PopupMenuItem::new(label("drives.format.custom_name")).on_click(
                            move |_, win, cx| {
                                let _ = target.update(cx, |p, cx| p.drive_style(&volume, win, cx));
                            },
                        ),
                    )
                    .separator();
                for (id, caption, icon) in ICONS {
                    let target = owner.clone();
                    let key = key.clone();
                    menu = menu.item(PopupMenuItem::new(label(caption)).icon(icon).on_click(
                        move |_, _, cx| {
                            let _ = target.update(cx, |p, cx| {
                                p.columns.drives.entry(key.clone()).or_default().icon =
                                    Some(id.to_owned());
                                p.commit_columns(cx);
                            });
                        },
                    ));
                }
                let target = owner.clone();
                let key = key.clone();
                menu.separator()
                    .item(PopupMenuItem::new(label("drives.format.reset")).on_click(
                        move |_, _, cx| {
                            let _ = target.update(cx, |p, cx| {
                                p.columns.drives.remove(&key);
                                p.commit_columns(cx);
                            });
                        },
                    ))
            })
    }

    fn place_row(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let Some(item) = self.computer_item(ix, cx) else {
            return div().into_any_element();
        };
        let target = item.menu_target();
        let drive = self.drives.items.get(ix);
        let usage = drive.and_then(|d| d.space).and_then(drive_usage);
        let (icon, name, subtitle) = match item {
            ComputerItem::Volume(d) => {
                let description = usage.map_or_else(
                    || label("drives.unavailable"),
                    |(s, _)| {
                        format!(
                            "{} {} / {}",
                            label("drives.free"),
                            format_size(s.available, false),
                            format_size(s.total, false)
                        )
                    },
                );
                let caption = self.drive_caption(d, cx);
                let name = if d.label.is_empty() || caption.contains(d.label.as_str()) {
                    caption.to_string()
                } else {
                    format!("{caption} · {}", d.label)
                };
                let description = format!("{} · {description}", self.path_label(&d.root));
                (self.drive_image(d, cx).render(), name, description)
            }
            ComputerItem::Trash => (
                Icon::new(assets::IconName::Trash)
                    .small()
                    .into_any_element(),
                trash_title(),
                label("files.open_desktop"),
            ),
            ComputerItem::Directory(key, path) => (
                FileIcon::local_folder(path).into_any_element(),
                label(key),
                self.path_label(path).to_string(),
            ),
            ComputerItem::Pinned(path) => (
                FileIcon::local_folder(path).into_any_element(),
                format!("{} · {}", label("places.explorer"), self.short_root(path)),
                self.path_label(path).to_string(),
            ),
        };
        let progress = usage.map(|(_, percent)| {
            Progress::new(("drive-usage", ix))
                .xsmall()
                .accessibility_label(format!("{name} · {}", label("drives.used")))
                .value(percent)
        });
        let hover = cx.theme().list_hover;
        let selected = ix == self.drives.place;
        self.options
            .selection
            .row(div(), selected, false, self.active, cx)
            .id(("place", ix))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_selected(selected)
            .aria_label(format!("{name} · {subtitle}"))
            .w_full()
            .h(rems(3.5))
            .px_3()
            .flex()
            .gap_3()
            .items_center()
            .map(|d| itinavis_ui_components::motion::hover_fill(d, (!selected).then_some(hover)))
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(name))
                    .children(progress)
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(subtitle),
                    ),
            )
            .when_some(drive, |d, drive| d.child(self.edit_drive_button(drive, cx)))
            .when_some(target, |row, target| {
                Self::drive_context(row, cx.weak_entity(), target)
            })
            .on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                if !pane.is_computer() {
                    return;
                }
                pane.drives.place = ix;
                if event.click_count() == 2 {
                    pane.open_place(cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    pub(crate) fn computer_view(&self, cx: &Context<Self>) -> AnyElement {
        let count = self.place_count(cx);
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .h_8()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .bg(cx.theme().list_head)
                    .child(format!(
                        "{} · {}     {} · {}",
                        label("settings.sections.drives"),
                        self.drives.items.len(),
                        label("files.folders.tree"),
                        self.system_places(cx).len()
                    ))
                    .child(
                        Button::new("place-favorites")
                            .ghost()
                            .small()
                            .icon(assets::IconName::Bookmark)
                            .label(label("places.favorites"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Bookmarks))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list(
                            "places",
                            count,
                            cx.processor(|p, range: Range<usize>, _, cx| {
                                range.map(|ix| p.place_row(ix, cx)).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.drives.place_scroll)
                        .size_full(),
                    )
                    .vertical_scrollbar(&self.drives.place_scroll),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Space, drive_usage};

    #[test]
    fn disk_usage_distinguishes_empty_full_and_unknown_capacity() {
        let percent = |total, available| drive_usage(Space { total, available }).map(|(_, p)| p);
        assert_eq!(percent(0, 0), None);
        assert_eq!(percent(1, u64::MAX), None);
        assert_eq!(percent(u64::MAX, u64::MAX), Some(0.));
        assert_eq!(percent(u64::MAX, 0), Some(100.));
        assert_eq!(percent(1024, 256), Some(75.));
        assert!(percent(u64::MAX, u64::MAX - 1).unwrap() > 0.);
    }
}
