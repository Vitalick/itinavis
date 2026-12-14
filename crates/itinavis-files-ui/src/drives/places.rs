//! A navigation rail backed by the pane's existing asynchronous volume catalog.
use super::*;
use crate::appearance::{file_accent, folder_icon};
use gpui_kit::component::{Selectable, button::ButtonRounded, scroll::ScrollableElement};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place<'a> {
    Heading(&'static str),
    Computer,
    Directory(&'static str, &'a Path),
    Pinned(&'a Path),
    Volume(&'a Drive),
}

impl Place<'_> {
    fn id(self) -> ElementId {
        match self {
            Self::Heading(key) | Self::Directory(key, _) => key.into(),
            Self::Computer => "places-computer".into(),
            Self::Pinned(path) => path_id(path, "pinned"),
            Self::Volume(drive) => path_id(&drive.root, "volume"),
        }
    }

    fn matching_depth(self, folder: &Path) -> Option<usize> {
        let path = match self {
            Self::Directory(_, path) | Self::Pinned(path) => path,
            Self::Volume(drive) => &drive.root,
            _ => return None,
        };
        folder.starts_with(path).then(|| path.components().count())
    }
}

fn path_id(path: &Path, kind: &'static str) -> ElementId {
    (ElementId::Path(Arc::from(path)), kind).into()
}

fn directory_icon(key: &str) -> assets::IconName {
    use assets::IconName as Glyph;
    match key {
        "place_home" => Glyph::House,
        "place_desktop" => Glyph::Monitor,
        "place_downloads" => Glyph::CircleArrowDown,
        "place_documents" => Glyph::FileText,
        "place_pictures" => Glyph::Image,
        "place_music" => Glyph::Music,
        "place_video" => Glyph::Film,
        "place_temp" => Glyph::FolderClock,
        _ => Glyph::Folder,
    }
}

impl FilePane {
    fn places<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = Place<'a>> {
        let finder = matches!(self.design(), FileDesign::Finder | FileDesign::Places);
        let local = self.drives.server.is_none();
        let dirs = self.system_places(cx);
        let pins = self.pinned_places(cx);
        let favorites = if finder {
            "place_favorites"
        } else {
            "place_quick_access"
        };
        let volumes = if finder || !local {
            "place_locations"
        } else {
            "pref_drives"
        };
        (local && !finder)
            .then_some(Place::Computer)
            .into_iter()
            .chain((!dirs.is_empty() || !pins.is_empty()).then_some(Place::Heading(favorites)))
            .chain(dirs.iter().map(|(key, path)| Place::Directory(key, path)))
            .chain(pins.iter().map(|path| Place::Pinned(path)))
            .chain((finder || !self.drives.items.is_empty()).then_some(Place::Heading(volumes)))
            .chain((local && finder).then_some(Place::Computer))
            .chain(self.drives.items.iter().map(Place::Volume))
    }

    pub(crate) fn places_sidebar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let finder = self.design() == FileDesign::Finder;
        let background = if finder {
            theme
                .sidebar
                .blend(file_accent(cx).opacity(0.055))
                .opacity(0.78)
        } else {
            theme.background.opacity(0.56)
        };
        div()
            .id("file-places")
            .test_support()
            .role(Role::Navigation)
            .aria_label(label("place_locations"))
            .relative()
            .h_full()
            .w(rems(12.5))
            .flex_shrink_0()
            .overflow_hidden()
            .border_r_1()
            .border_color(theme.border.opacity(0.78))
            .bg(background)
            .child(
                uniform_list(
                    "places-list",
                    self.places(cx).count(),
                    cx.processor(|pane, range: Range<usize>, _, cx| {
                        let selected = if pane.is_computer() {
                            Some(Place::Computer)
                        } else {
                            pane.places(cx)
                                .filter_map(|place| {
                                    place
                                        .matching_depth(&pane.folder.path)
                                        .map(|depth| (depth, place))
                                })
                                .max_by_key(|(depth, _)| *depth)
                                .map(|(_, place)| place)
                        };
                        pane.places(cx)
                            .skip(range.start)
                            .take(range.len())
                            .map(|place| pane.place_button(place, selected == Some(place), cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.drives.sidebar_scroll)
                .size_full(),
            )
            .vertical_scrollbar(&self.drives.sidebar_scroll)
    }

    fn place_button(&self, place: Place<'_>, selected: bool, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let finder = self.design() == FileDesign::Finder;
        let accent = file_accent(cx);
        let row = div()
            .w_full()
            .h_8()
            .when(finder || self.options.compact, |d| d.h_7())
            .flex()
            .items_center()
            .px_1()
            .when(finder, |d| d.px_2());
        let icon = |glyph: assets::IconName| {
            use gpui_kit::component::{emerald, orange, rose, violet};
            let shade = if theme.is_dark() { 400 } else { 600 };
            let color = match (finder, glyph) {
                (false, assets::IconName::House) => orange(shade),
                (false, assets::IconName::CircleArrowDown) => emerald(shade),
                (false, assets::IconName::Music) => rose(shade),
                (false, assets::IconName::Film) => violet(shade),
                _ => accent,
            };
            Icon::new(glyph)
                .small()
                .text_color(color)
                .into_any_element()
        };
        let (glyph, title, hint, target) = match place {
            Place::Computer => (
                icon(assets::IconName::Monitor),
                label("all_drives").into(),
                None,
                None,
            ),
            Place::Directory(key, path) => (
                icon(directory_icon(key)),
                label(key).into(),
                Some(self.path_label(path)),
                Some(path.to_path_buf()),
            ),
            Place::Pinned(path) => (
                folder_icon(self.design(), cx).into_any_element(),
                self.short_root(path),
                Some(format!("{} · {}", label("place_explorer"), self.path_label(path)).into()),
                Some(path.to_path_buf()),
            ),
            Place::Volume(drive) => {
                let name = match &self.drives.server {
                    Some(server) if drive.root.parent().is_none() => {
                        format!("{server} · {}", self.path_label(&drive.root)).into()
                    }
                    _ => self.drive_caption(drive, cx),
                };
                (
                    self.drive_image(drive, cx).render(),
                    name,
                    Some(self.drive_title(drive, cx).into()),
                    Some(drive.root.clone()),
                )
            }
            Place::Heading(key) => {
                return row
                    .id(place.id())
                    .items_end()
                    .child(
                        div()
                            .px_2()
                            .pb_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(label(key)),
                    )
                    .into_any_element();
            }
        };
        let volume = matches!(place, Place::Volume(_));
        let button = Button::new(place.id())
            .ghost()
            .compact()
            .w_full()
            .h_full()
            .rounded(if finder {
                ButtonRounded::Medium
            } else {
                ButtonRounded::Small
            })
            .selected(selected)
            .aria_selected(selected)
            .when(selected, |b| {
                b.bg(if finder {
                    theme.foreground.opacity(0.105)
                } else {
                    accent.opacity(0.15)
                })
            })
            .accessibility_label(title.clone())
            .when_some(hint, |b, hint| b.tooltip(hint))
            .child(
                div()
                    .size_4()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(finder, |d| d.text_color(accent))
                    .child(glyph),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(theme.foreground)
                    .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(title),
            )
            .when(matches!(place, Place::Pinned(_)), |b| {
                b.child(
                    Icon::new(assets::IconName::Pin)
                        .xsmall()
                        .text_color(theme.muted_foreground),
                )
            })
            .on_click(cx.listener(move |pane, _, _, cx| {
                if let Some(path) = &target {
                    if volume {
                        pane.switch_drive(path, cx);
                    } else {
                        cx.emit(PaneEvent::Activate);
                        pane.go_to(path.clone(), cx);
                    }
                } else {
                    cx.emit(PaneEvent::Activate);
                    pane.show_computer(cx);
                }
            }));
        row.relative()
            .py_0p5()
            .child(button)
            .when(selected && !finder, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_1()
                        .top_2()
                        .bottom_2()
                        .w(px(3.))
                        .rounded_full()
                        .bg(accent),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Drive, DriveKind, FileDesign, FilePane, PaneOptions, path_id};
    use gpui_kit::{
        AnyWindowHandle, AppContext, Entity, TestAppContext, px, size, test::TestWindowExt,
    };
    use itinavis_files::{Entry, FileSource, LocalFiles, Location};
    use std::{io, path::Path, sync::Arc};

    async fn open(
        folder: Location,
        design: FileDesign,
        cx: &mut TestAppContext,
    ) -> (AnyWindowHandle, Entity<FilePane>) {
        let options = PaneOptions {
            design,
            ..Default::default()
        };
        let pair = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                    cx.new(|cx| FilePane::new(folder, options, cx))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(pair.0, size(px(1100.), px(720.)));
        cx.run_until_parked();
        pair
    }

    #[gpui_kit::test]
    async fn places_follow_the_current_path_and_preserve_history(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let downloads = temp.path().join("Downloads");
        let project = downloads.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let (window, pane) = open(
            Location {
                source: Arc::new(LocalFiles),
                path: project.clone(),
            },
            FileDesign::Explorer,
            cx,
        )
        .await;
        pane.update(cx, |p, cx| {
            let drive = Drive::new(temp.path(), DriveKind::Local);
            let catalog = &p.drives.monitor.as_ref().unwrap().0;
            catalog.update(cx, |catalog, _| {
                catalog.drives = vec![drive.clone()];
                catalog.places = vec![("place_downloads", downloads.clone())];
                catalog.pinned = vec![project.clone()];
            });
            p.drives.items = vec![drive];
            cx.notify();
        });
        let pin = || path_id(&project, "pinned");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("file-places").visible());
            assert_eq!(win.find(pin()).selected(), Some(true));
            assert_ne!(win.find("place_downloads").selected(), Some(true));
            assert!(
                win.find("places-computer").bounds().top()
                    < win.find("place_downloads").bounds().top()
            );
            win.click("place_downloads", cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, cx| {
            assert_eq!(p.folder.path, downloads);
            p.set_design(Some(FileDesign::Finder), cx);
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(
                win.find("places-computer").bounds().top()
                    > win.find("place_downloads").bounds().top()
            );
            assert_eq!(win.find("place_downloads").selected(), Some(true));
            win.click("places-computer", cx);
            assert!(pane.read(cx).is_computer());
            assert_eq!(win.find("places-computer").selected(), Some(true));
            win.click(pin(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, cx| {
            assert_eq!(p.folder.path, project);
            p.history(false, cx);
            assert!(p.is_computer());
        });
    }

    struct Remote;

    impl FileSource for Remote {
        fn is_remote(&self) -> bool {
            true
        }
        fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
            Ok(Vec::new())
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    #[gpui_kit::test]
    async fn remote_locations_never_offer_local_paths_and_obey_locks(cx: &mut TestAppContext) {
        let (window, pane) = open(
            Location {
                source: Arc::new(Remote),
                path: "/work".into(),
            },
            FileDesign::Finder,
            cx,
        )
        .await;
        let root = || path_id(Path::new("/"), "volume");
        pane.update(cx, |p, cx| p.set_path_locked(true, cx));
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("places-computer").is_none());
            assert!(win.try_find("place_home").is_none());
            assert_eq!(
                win.find(path_id(Path::new("/work"), "volume")).selected(),
                Some(true)
            );
            win.click(root(), cx);
            assert_eq!(pane.read(cx).folder.path, Path::new("/work"));
            assert_eq!(
                pane.read(cx).error,
                Some(itinavis::label("tab_path_locked"))
            );
            pane.update(cx, |p, cx| p.set_path_locked(false, cx));
            win.click(root(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(pane.read(cx).folder.source.is_remote());
            assert_eq!(pane.read(cx).folder.path, Path::new("/"));
        });
    }
}
