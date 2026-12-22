//! A navigation rail backed by the pane's existing asynchronous volume catalog.
use super::*;
use crate::appearance::file_accent;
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

impl FilePane {
    fn places<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = Place<'a>> {
        let finder = matches!(self.design(), FileDesign::Finder | FileDesign::Places);
        let local = self.drives.server.is_none();
        let dirs = self.system_places(cx);
        let pins = self.pinned_places(cx);
        let favorites = if finder {
            "places.favorites"
        } else {
            "places.quick_access"
        };
        let volumes = if finder || !local {
            "places.locations"
        } else {
            "settings.sections.drives"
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
            .aria_label(label("places.locations"))
            .relative()
            .h_full()
            .w(rems(if cfg!(target_os = "macos") { 15. } else { 12.5 }))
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
                                        .matching_depth(&pane.displayed_folder().host_entry().path)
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
        let (glyph, title, hint, target) = match place {
            Place::Computer => (
                Icon::new(assets::IconName::Monitor)
                    .small()
                    .text_color(accent)
                    .into_any_element(),
                label("drives.all").into(),
                None,
                None,
            ),
            Place::Directory(key, path) => (
                FileIcon::local_folder(path).into_any_element(),
                label(key).into(),
                Some(self.path_label(path)),
                Some(path.to_path_buf()),
            ),
            Place::Pinned(path) => (
                FileIcon::local_folder(path).into_any_element(),
                self.short_root(path),
                Some(format!("{} · {}", label("places.explorer"), self.path_label(path)).into()),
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
            .toggled(selected)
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
            .map(|button| match place {
                Place::Volume(drive) if self.drives.server.is_none() => Self::drive_context(
                    button,
                    cx.weak_entity(),
                    DriveTarget::Volume(drive.root.clone()),
                ),
                Place::Computer => {
                    Self::drive_context(button, cx.weak_entity(), DriveTarget::Computer)
                }
                _ => button,
            })
            .on_click(cx.listener(move |pane, _, _, cx| {
                if let Some(path) = &target {
                    if volume {
                        pane.switch_drive(path, cx);
                    } else {
                        cx.emit(PaneEvent::Activate);
                        pane.go_to_host(path.clone(), cx);
                    }
                } else {
                    cx.emit(PaneEvent::Activate);
                    pane.show_computer(cx);
                }
            }));
        #[cfg(any(target_os = "macos", test))]
        let eject = match place {
            Place::Volume(drive) if self.can_eject_here(drive, cx) => {
                let drive = drive.clone();
                let title = format!(
                    "{} · {}",
                    label("drives.eject"),
                    self.drive_name(&drive, cx)
                );
                Some(
                    Button::new(path_id(&drive.root, "eject"))
                        .ghost()
                        .compact()
                        .flex_none()
                        .icon(assets::IconName::Eject)
                        .accessibility_label(title.clone())
                        .tooltip(title)
                        .disabled(self.drives.removing.contains(&drive.root))
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            #[cfg(target_os = "macos")]
                            pane.remove_volume(drive.clone(), super::macos::eject, cx);
                            #[cfg(all(test, not(target_os = "macos")))]
                            pane.remove_volume(
                                drive.clone(),
                                |_| panic!("unexpected real mount"),
                                cx,
                            );
                        })),
                )
            }
            _ => None,
        };
        #[cfg(any(target_os = "macos", test))]
        let button = if let Some(eject) = eject {
            div()
                .flex()
                .items_center()
                .size_full()
                .child(button.flex_1().min_w_0())
                .child(eject)
                .into_any_element()
        } else {
            button.into_any_element()
        };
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

    #[cfg(any(target_os = "macos", test))]
    fn can_eject_here(&self, drive: &Drive, cx: &App) -> bool {
        matches!(self.design(), FileDesign::Finder | FileDesign::Places)
            && self.drives.server.is_none()
            && self
                .drives
                .monitor
                .as_ref()
                .and_then(|(catalog, _)| catalog.read(cx).extras.get(&drive.root))
                .is_some_and(|volume| volume.ejectable)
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
                catalog.places = vec![("places.downloads", downloads.clone())];
                catalog.pinned = vec![project.clone()];
            });
            p.drives.items = vec![drive];
            cx.notify();
        });
        let pin = || path_id(&project, "pinned");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("file-places").visible());
            assert_eq!(win.find(pin()).checked(), Some(true));
            assert_ne!(win.find("places.downloads").checked(), Some(true));
            assert!(
                win.find("places-computer").bounds().top()
                    < win.find("places.downloads").bounds().top()
            );
            win.click("places.downloads", cx);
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
                    > win.find("places.downloads").bounds().top()
            );
            assert_eq!(win.find("places.downloads").checked(), Some(true));
            win.click("places-computer", cx);
            assert!(pane.read(cx).is_computer());
            assert_eq!(win.find("places-computer").checked(), Some(true));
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

    #[gpui_kit::test]
    async fn eject_button_is_separate_from_navigation_and_checks_the_mount(
        cx: &mut TestAppContext,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let (window, pane) = open(
            Location {
                source: Arc::new(LocalFiles),
                path: temp.path().to_owned(),
            },
            FileDesign::Finder,
            cx,
        )
        .await;
        let root = temp.path().join("mock image");
        let other = temp.path().join("fixed disk");
        pane.update(cx, |p, cx| {
            let drives = vec![
                Drive::new(&root, DriveKind::Removable),
                Drive::new(&other, DriveKind::Local),
            ];
            p.drives
                .monitor
                .as_ref()
                .unwrap()
                .0
                .update(cx, |catalog, _| {
                    catalog.drives.clone_from(&drives);
                    catalog.places.clear();
                    catalog.pinned.clear();
                    catalog.extras.entry(root.clone()).or_default().ejectable = true;
                });
            p.drives.items = drives;
            cx.notify();
        });
        for design in [FileDesign::Explorer, FileDesign::Finder, FileDesign::Places] {
            pane.update(cx, |p, cx| p.set_design(Some(design), cx));
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.try_find(path_id(&other, "eject")).is_none());
                if design == FileDesign::Explorer {
                    assert!(win.try_find(path_id(&root, "eject")).is_none());
                } else {
                    let id = path_id(&root, "eject");
                    assert!(
                        win.find(id.clone()).bounds().left()
                            >= win.find(path_id(&root, "volume")).bounds().right()
                    );
                    win.click(id, cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
            pane.update(cx, |p, _| {
                assert_eq!(p.folder.path, temp.path());
                assert_eq!(p.drives.items.len(), 2);
                assert!(p.drives.removing.is_empty());
                if design != FileDesign::Explorer {
                    assert!(p.error.is_none());
                    assert!(
                        p.drives
                            .removal_message()
                            .unwrap()
                            .contains(&itinavis::label("drives.disconnected"))
                    );
                    let drive = p.drives.items[0].clone();
                    p.drives
                        .finish_removal(drive.clone(), Err(itinavis::label("drives.eject_busy")));
                    p.drives.finish_removal(p.drives.items[1].clone(), Ok(()));
                    let message = p.drives.removal_message().unwrap();
                    assert!(message.contains(&itinavis::label("drives.eject_busy")));
                    assert!(message.contains("mock image"));
                    p.drives.finish_removal(drive, Ok(()));
                    assert!(p.drives.removal_message().is_none());
                }
            });
        }
    }

    #[gpui_kit::test]
    async fn drive_context_cancel_returns_focus_to_the_same_picker(cx: &mut TestAppContext) {
        use gpui_kit::{
            Bounds, Focusable, InteractiveElement, ParentElement, TestSupportExt,
            component::menu::PopupMenuItem, div, point,
        };

        let temp = tempfile::tempdir().unwrap();
        let (window, pane) = open(
            Location {
                source: Arc::new(LocalFiles),
                path: temp.path().to_owned(),
            },
            FileDesign::Places,
            cx,
        )
        .await;
        pane.update(cx, |p, cx| {
            p.drives.items = vec![Drive::new(temp.path(), DriveKind::Local)];
            cx.notify();
        });
        cx.update_window(window, |_, win, cx| {
            win.simulate_popup_room(Some(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1800.), px(1100.)),
            )));
            win.render_frame(cx);
            win.click("browser-drive", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let picker = pane.read_with(cx, |p, _| p.drives.picker_id().unwrap());
        for cancel in [true, false] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                // A picker can extend past the window on X11. A child drawn
                // inside the window would be clipped or hidden by the picker.
                let at = point(win.viewport_size().width + px(20.), px(100.));
                pane.update(cx, |p, cx| {
                    let owner = cx.weak_entity();
                    p.show_desktop_menu(
                        at,
                        |menu| {
                            menu.item(
                                PopupMenuItem::element(|_, _| {
                                    div().id("drive-action").test_support().child("Test")
                                })
                                .on_click(move |_, _, cx| {
                                    owner
                                        .update(cx, |p, cx| p.close_drive_picker(Some(picker), cx))
                                        .unwrap();
                                }),
                            )
                        },
                        win,
                        cx,
                    );
                });
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find(("drive-menu-icon", 0usize)).visible());
                assert!(pane.read(cx).drives.desktop.is_some());
                assert!(win.find("drive-action").bounds().left() > win.viewport_size().width);
                if cancel {
                    win.press("escape", cx);
                } else {
                    win.press("down", cx);
                    win.press("enter", cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let p = pane.read(cx);
                assert!(p.drives.desktop.is_none());
                assert_eq!(p.drives.picker_id(), cancel.then_some(picker));
                if let Some(popup) = &p.drives.popup {
                    assert!(popup.menu.focus_handle(cx).is_focused(win));
                }
                assert_eq!(p.folder.path, temp.path());
            })
            .unwrap();
        }
    }

    #[cfg(windows)]
    #[gpui_kit::test]
    async fn secondary_click_targets_the_drive_without_navigating(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let (window, pane) = open(
            Location {
                source: Arc::new(LocalFiles),
                path: temp.path().to_owned(),
            },
            FileDesign::Explorer,
            cx,
        )
        .await;
        let other = Path::new(r"Z:\");
        pane.update(cx, |p, cx| {
            let drives = vec![
                Drive::new(temp.path().ancestors().last().unwrap(), DriveKind::Local),
                Drive::new(other, DriveKind::Removable),
            ];
            let catalog = &p.drives.monitor.as_ref().unwrap().0;
            catalog.update(cx, |catalog, _| {
                catalog.drives.clone_from(&drives);
                catalog.places.clear();
                catalog.pinned.clear();
            });
            p.drives.items = drives;
            p.drives.last.insert(other.into(), other.join("remembered"));
            cx.notify();
        });
        for sidebar in [false, true] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if sidebar {
                    win.right_click(path_id(other, "volume"), cx);
                } else {
                    win.click("browser-drive", cx);
                    win.render_frame(cx);
                    win.within("popup-menu").right_click(3usize, cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
            pane.update(cx, |p, _| {
                // The headless window has no HWND. Its error identifies exactly
                // which path would have been handed to the native menu.
                assert_eq!(
                    p.error.take(),
                    Some(format!(
                        "{} · {}",
                        itinavis::label("drives.menu_error"),
                        other.display()
                    ))
                );
                assert_eq!(p.drives.popup.is_some(), !sidebar);
                assert_eq!(p.folder.path, temp.path());
                assert_eq!(p.drives.destination(other, false), other.join("remembered"));
            });
            if !sidebar {
                cx.update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    assert!(win.find("popup-menu").visible());
                    win.press("escape", cx);
                })
                .unwrap();
                cx.run_until_parked();
            }
        }

        pane.update(cx, |p, cx| {
            p.set_design(Some(FileDesign::Classic), cx);
            p.options.drive_bar = true;
            p.options.drive_selector = true;
            cx.notify();
        });
        let current = temp
            .path()
            .ancestors()
            .last()
            .unwrap()
            .display()
            .to_string();
        let computer = itinavis::label("drives.all");
        let trash = super::trash_title();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let check = |title: &str, cx: &mut gpui_kit::App| {
                pane.update(cx, |p, _| {
                    assert_eq!(
                        p.error.take(),
                        Some(format!(
                            "{} · {title}",
                            itinavis::label("drives.menu_error")
                        ))
                    );
                    assert_eq!(p.folder.path, temp.path());
                });
            };
            win.right_click(("drive", 1usize), cx);
            check(&other.display().to_string(), cx);
            win.right_click("drive-selector", cx);
            check(&current, cx);
            win.right_click("this-computer", cx);
            check(&computer, cx);
            assert!(!pane.read(cx).is_computer());
            win.click("drive-selector", cx);
            win.render_frame(cx);
            for (ix, name) in [(0usize, &computer), (2, &current), (5, &trash)] {
                win.within("popup-menu").right_click(ix, cx);
                check(name, cx);
                win.render_frame(cx);
                assert!(win.find("popup-menu").visible());
            }
            win.within("popup-menu").click(0usize, cx);
            win.render_frame(cx);
            assert!(pane.read(cx).is_computer());
            win.right_click(("place", 1usize), cx);
            check(&other.display().to_string(), cx);
            win.right_click(("place", 2usize), cx);
            check(&trash, cx);
            pane.update(cx, |p, cx| {
                p.step(1, cx);
                p.open_context(win, cx);
            });
            check(&other.display().to_string(), cx);
            assert!(pane.read(cx).is_computer());
        })
        .unwrap();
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
            assert!(win.try_find("places.home").is_none());
            win.right_click(root(), cx);
            assert!(pane.read(cx).error.is_none());
            assert_eq!(
                win.find(path_id(Path::new("/work"), "volume")).checked(),
                Some(true)
            );
            win.click(root(), cx);
            assert_eq!(pane.read(cx).folder.path, Path::new("/work"));
            assert_eq!(
                pane.read(cx).error,
                Some(itinavis::label("tabs.status.path_locked"))
            );
            pane.update(cx, |p, cx| p.set_path_locked(false, cx));
            win.click(root(), cx);
            win.render_frame(cx);
            assert_eq!(win.find(root()).checked(), Some(true));
            assert_eq!(
                win.find(path_id(Path::new("/work"), "volume")).checked(),
                Some(false)
            );
            assert!(win.find("remote-listing-progress").visible());
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(pane.read(cx).folder.source.is_remote());
            assert_eq!(pane.read(cx).folder.path, Path::new("/"));
        });
    }
}
