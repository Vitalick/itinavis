use super::{ColumnSet, SortKey, values};
use itinavis_files::{Entry, Kind};

#[test]
fn type_and_metadata_ties_use_the_full_name_independently_of_last_sort() {
    let names = |entries: &[Entry]| {
        entries
            .iter()
            .map(|e| values::value(e, "name", false).unwrap())
            .collect::<Vec<_>>()
    };
    let mut entries = ["z.js", "app.js.map", "app.js", "app.css", "App.JS", "а.js"].map(|name| {
        let mut item = Entry::posix(name.into(), Kind::File, Some(4));
        item.metadata.permissions = Some(0o644);
        item.metadata.attributes = Some(0x20);
        item.metadata.uid = Some(42);
        item.metadata.gid = Some(7);
        item.metadata.modified = Some(UNIX_EPOCH);
        item
    });
    let by_name = ["app.css", "App.JS", "app.js", "app.js.map", "z.js", "а.js"];
    let mut set = ColumnSet::default();
    values::sort(&mut entries, &set.sort);
    assert_eq!(names(&entries), by_name);
    set.change_sort("name", false);
    values::sort(&mut entries, &set.sort);
    assert_eq!(
        names(&entries),
        by_name.into_iter().rev().collect::<Vec<_>>()
    );
    set.change_sort("extension", false);
    values::sort(&mut entries, &set.sort);
    assert_eq!(
        names(&entries),
        ["app.css", "App.JS", "app.js", "z.js", "а.js", "app.js.map"]
    );
    set.change_sort("extension", false);
    values::sort(&mut entries, &set.sort);
    assert_eq!(
        names(&entries),
        ["app.js.map", "App.JS", "app.js", "z.js", "а.js", "app.css"]
    );
    for id in [
        "size",
        "modified",
        "permissions",
        "owner",
        "group",
        "attributes",
    ] {
        for _ in 0..2 {
            entries.reverse();
            set.change_sort(id, false);
            values::sort(&mut entries, &set.sort);
            assert_eq!(names(&entries), by_name, "{id}");
        }
    }
}

#[test]
fn explicit_secondary_keys_precede_the_automatic_name_tiebreaker() {
    let mut entries = [("z", 1), ("b", 2), ("a", 2)]
        .map(|(name, size)| Entry::posix(format!("{name}.js").into(), Kind::File, Some(size)));
    let mut set = ColumnSet::default();
    set.change_sort("extension", false);
    set.change_sort("size", true);
    values::sort(&mut entries, &set.sort);
    assert_eq!(
        entries.each_ref().map(|e| e.path.to_str().unwrap()),
        ["a.js", "b.js", "z.js"]
    );
    set.change_sort("name", true);
    set.change_sort("name", true);
    values::sort(&mut entries, &set.sort);
    assert_eq!(
        entries.each_ref().map(|e| e.path.to_str().unwrap()),
        ["b.js", "a.js", "z.js"]
    );
}

#[test]
fn secondary_fields_keep_unknown_last_and_zero_known() {
    let mut entries = [("a", None), ("b", Some(0)), ("c", Some(0)), ("d", Some(2))]
        .map(|(name, size)| Entry::posix(name.into(), Kind::File, size));
    values::sort(
        &mut entries,
        &[
            SortKey {
                id: "size".into(),
                descending: false,
            },
            SortKey {
                id: "name".into(),
                descending: true,
            },
        ],
    );
    assert!(entries[0].path.ends_with("c"));
    assert!(entries[1].path.ends_with("b"));
    assert_eq!(entries[3].size, None);
    let mut set = ColumnSet::default();
    set.change_sort("size", false);
    values::sort(&mut entries, &set.sort);
    assert_eq!(entries[0].size, Some(2));
    assert_eq!(entries[3].size, None);
}

use super::{Column, ColumnSettings, FilePane, Navigation, PaneOptions};
use gpui_kit::{
    AppContext, Modifiers, ScrollDelta, TestAppContext, point, px, size, test::TestWindowExt,
};
use itinavis_files::{FileSource, Location};
use std::{
    io::{self, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};

#[gpui_kit::test]
fn cursor_and_marked_rows_keep_their_own_fill_colors(cx: &mut TestAppContext) {
    use super::FileColors;
    let c = FileColors {
        foreground: Some(0x020304),
        background: Some(0x050607),
        marked: Some(0x111213),
        cursor: Some(0x212223),
        cursor_text: Some(0x313233),
        inverse_cursor: true,
        inverse_selection: true,
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        let color = |n| Some(gpui_kit::Hsla::from(gpui_kit::rgb(n)));
        let cursor = (color(0x313233), color(0x212223));
        assert_eq!(c.row_colors(true, false, cx), cursor);
        assert_eq!(c.row_colors(true, true, cx), cursor);
        assert_eq!(
            c.row_colors(false, true, cx),
            (color(0x050607), color(0x111213))
        );
        assert_eq!(c.row_colors(false, false, cx), (None, None));
        let outline = FileColors {
            inverse_cursor: false,
            inverse_selection: false,
            ..c
        };
        assert_eq!(
            outline.row_colors(true, false, cx),
            (color(0x020304), color(0x050607))
        );
        assert_eq!(outline.row_colors(false, true, cx), (color(0x111213), None));
    });
}

#[derive(Default)]
struct Source(AtomicUsize);

impl FileSource for Source {
    fn is_remote(&self) -> bool {
        true
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        let count = if folder == Path::new("/large") {
            10_000
        } else {
            200
        };
        Ok((0..count)
            .map(|i| {
                let mut item = Entry::posix(
                    folder.join(format!("отчёт-{i:03}.txt")),
                    Kind::File,
                    Some(i),
                );
                item.metadata.modified = Some(UNIX_EPOCH + Duration::from_secs(i));
                item.metadata.uid = Some(0);
                item
            })
            .collect())
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[test]
fn normalize_keeps_provider_ids_and_pinned_name_and_protects_bounds() {
    let mut set = ColumnSet {
        fields: vec![Column {
            id: "wdx.hash.sha256".into(),
            width: 0,
            visible: true,
        }],
        brief_width: 1,
        sort: Vec::new(),
        ..Default::default()
    };
    set.normalize();
    assert_eq!(set.fields[0].id, "name");
    assert!(set.fields[0].visible);
    assert_eq!(set.fields[1].id, "wdx.hash.sha256");
    assert!(set.fields[1].width >= 42 && set.brief_width >= 80);
    set.move_field(1, 0);
    assert_eq!(set.fields[0].id, "name");
    set.pin_name = false;
    set.move_field(1, 0);
    assert_eq!(set.fields[0].id, "wdx.hash.sha256");
    assert_eq!(set.sort[0].id, "name");
    let mut entry = Entry::posix("/long".into(), Kind::File, Some(0));
    assert_eq!(values::value(&entry, "modified", false), None);
    assert_eq!(values::value(&entry, "owner", false), None);
    assert_eq!(values::value(&entry, &set.fields[0].id, false), None);
    entry.metadata.permissions = Some(0o4750);
    entry.metadata.attributes = Some(0x23);
    entry.metadata.uid = Some(0);
    assert_eq!(
        values::value(&entry, "permissions", false).as_deref(),
        Some("4750")
    );
    assert_eq!(
        values::value(&entry, "attributes", false).as_deref(),
        Some("RHA")
    );
    assert_eq!(values::value(&entry, "owner", false).as_deref(), Some("0"));
}

fn aligned_cell(
    win: &mut gpui_kit::Window,
    file: &Arc<Path>,
    ix: usize,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    let header = win.find(("column", ix)).bounds();
    let row = win.within(file.clone()).find(("field-value", ix)).bounds();
    assert_eq!(header.left(), row.left(), "column {ix}");
    assert_eq!(header.right(), row.right(), "column {ix}");
    header
}

#[gpui_kit::test]
fn local_type_order_is_independent_of_size_and_layout(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    for (name, data) in [("a.js", "1"), ("b.js", "22"), ("a.js.map", "333")] {
        std::fs::write(dir.path().join(name), data).unwrap();
    }
    let folder = Location {
        source: Arc::new(itinavis_files::LocalFiles),
        path: dir.path().into(),
    };
    let pane = cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        use super::FileLayout;
        for (layout, brief) in [
            (FileLayout::List, false),
            (FileLayout::List, true),
            (FileLayout::SmallIcons, false),
            (FileLayout::LargeIcons, false),
        ] {
            p.change_layout(layout, brief, cx);
            p.sort_column("size", false, cx);
            assert!(p.entries[0].path.ends_with("a.js.map"));
            p.sort_column("extension", false, cx);
            assert!(p.entries[0].path.ends_with("a.js"));
            assert!(p.entries[1].path.ends_with("b.js"));
            assert!(p.entries[2].path.ends_with("a.js.map"));
        }
    });
}

#[gpui_kit::test]
async fn local_details_fill_default_and_name_only_layouts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("отчёт.txt");
    std::fs::write(&file, "local").unwrap();
    let first = Arc::<Path>::from(file.as_path());
    let folder = Location {
        source: Arc::new(itinavis_files::LocalFiles),
        path: dir.path().into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    for (width, name_only, pinned) in [
        (1240., false, true),
        (960., true, true),
        (164., true, true),
        (860., true, false),
    ] {
        let mut settings = ColumnSettings::default();
        if name_only {
            for field in &mut settings.local.fields {
                field.visible = field.id == "name";
            }
            settings.local.pin_name = pinned;
            pane.update(cx, |p, cx| p.set_columns(settings.clone(), cx));
        }
        cx.simulate_window_resize(window, size(px(width), px(480.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(pane.read(cx).set(), &settings.local);
            assert!(win.try_find("column-scroll").is_none());
            let mut end = None;
            for (ix, field) in settings.local.fields.iter().enumerate() {
                if !field.visible {
                    assert!(win.try_find(("column", ix)).is_none());
                    assert!(
                        win.within(first.clone())
                            .try_find(("field-value", ix))
                            .is_none()
                    );
                    continue;
                }
                let cell = aligned_cell(win, &first, ix);
                if !name_only {
                    assert!(cell.size.width > px(f32::from(field.width)), "{}", field.id);
                }
                if let Some(end) = end {
                    assert_eq!(cell.left(), end);
                } else {
                    assert_eq!(
                        cell.left(),
                        win.find(first.clone()).bounds().left() + px(1.)
                    );
                }
                end = Some(cell.right());
            }
            let controls = win.find("list-mode").bounds();
            assert!(
                (end.unwrap() - controls.left()).abs() <= px(1.),
                "{end:?} {controls:?}"
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn narrow_details_scroll_to_the_last_field_and_restore_manual_widths(
    cx: &mut TestAppContext,
) {
    let folder = Location {
        source: Arc::new(Source::default()),
        path: "/work".into(),
    };
    let first = Arc::<Path>::from(Path::new("/work/отчёт-000.txt"));
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    let mut settings = ColumnSettings::default();
    settings.remote.set_width("name", 0);
    settings.remote.set_width("extension", 0);
    settings.remote.set_width("size", 121);
    settings.remote.set_width("modified", 214);
    pane.update(cx, |p, cx| p.set_columns(settings, cx));
    cx.simulate_window_resize(window, size(px(1190.), px(480.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(aligned_cell(win, &first, 0).size.width, px(84.));
        assert_eq!(aligned_cell(win, &first, 1).size.width, px(42.));
        let start = win.find(("resize-field", 1usize)).bounds().center();
        win.drag(start, start + point(px(40.), px(0.)), cx);
        win.render_frame(cx);
        assert_eq!(aligned_cell(win, &first, 1).size.width, px(82.));
    })
    .unwrap();
    cx.run_until_parked();
    let mut saved = cx.update(|cx| pane.read(cx).columns().clone());
    saved.named.insert("Операции".into(), saved.remote.clone());
    let json = serde_json::to_vec(&saved).unwrap();
    pane.update(cx, |p, cx| p.set_columns(ColumnSettings::default(), cx));
    pane.update(cx, |p, cx| {
        p.set_columns(serde_json::from_slice(&json).unwrap(), cx)
    });
    for width in [238., 1240.] {
        cx.simulate_window_resize(window, size(px(width), px(480.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(pane.read(cx).columns(), &saved);
            let name = aligned_cell(win, &first, 0);
            for (ix, expected) in [(0, 84.), (1, 82.), (2, 121.), (3, 214.)] {
                assert_eq!(aligned_cell(win, &first, ix).size.width, px(expected));
            }
            let controls = win.find("list-mode").bounds();
            if width < 300. {
                let last = saved.remote.fields.len() - 1;
                assert!(aligned_cell(win, &first, last).left() > controls.left());
                win.scroll(
                    "column-scroll",
                    ScrollDelta::Pixels(point(px(-4096.), px(0.))),
                    cx,
                );
                win.render_frame(cx);
                let right = aligned_cell(win, &first, last);
                assert_eq!(aligned_cell(win, &first, 0), name);
                assert!(right.left() >= name.right());
                assert!(
                    (right.right() - controls.left()).abs() <= px(1.),
                    "{right:?} {controls:?}"
                );
                assert!(win.find(("resize-field", last)).visible());
                win.scroll(
                    "column-scroll",
                    ScrollDelta::Pixels(point(px(4096.), px(0.))),
                    cx,
                );
                win.render_frame(cx);
            } else {
                assert!(win.try_find("column-scroll").is_none());
            }
            assert_eq!(aligned_cell(win, &first, 1).left(), name.right());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn navigation_and_sort_headers_keep_separate_translucent_bands(cx: &mut TestAppContext) {
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};

    let folder = Location {
        source: Arc::new(Source::default()),
        path: "/work".into(),
    };
    let (window, _pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(940.), px(480.)));
    cx.run_until_parked();
    let first = Arc::<Path>::from(Path::new("/work/отчёт-000.txt"));
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        cx.update_window(window, |_, win, cx| {
            Theme::change(mode, Some(win), cx);
            win.render_frame(cx);
            let scale = win.scale_factor();
            let quads = win.painted_quads();
            let band = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| {
                let center = bounds.scale(scale).center();
                quads
                    .iter()
                    .find(|q| {
                        q.bounds.contains(&center)
                            && q.content_mask.bounds.contains(&center)
                            && q.bounds.size.width.as_f32() > 900. * scale
                            && q.background
                                .as_solid()
                                .is_some_and(|color| color.a > 0. && color.a < 1.)
                    })
                    .expect("full-width translucent surface")
            };
            let path = band(win.find("current-path").bounds());
            let header = band(aligned_cell(win, &first, 0));
            assert_ne!(path.background.as_solid(), header.background.as_solid());
            assert_eq!(path.bounds.bottom(), header.bounds.top());
            let rem = f32::from(win.rem_size()) * scale;
            assert_eq!(path.bounds.size.height.as_f32(), rem * 2.5);
            assert_eq!(header.bounds.size.height.as_f32(), rem * 2.);
            // GPUI paints square borders as solid strips clipped to each edge.
            let edge = cx.theme().table_row_border.opacity(0.80);
            for top in [true, false] {
                assert!(quads.iter().any(|q| {
                    let visible = q.bounds.intersect(&q.content_mask.bounds);
                    q.background.as_solid() == Some(edge)
                        && visible.left() == header.bounds.left()
                        && visible.right() == header.bounds.right()
                        && visible.size.height.as_f32() == scale
                        && if top {
                            visible.top() == header.bounds.top()
                        } else {
                            visible.bottom() == header.bounds.bottom()
                        }
                }));
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn browser_designs_keep_columns_and_selected_rows_aligned(cx: &mut TestAppContext) {
    use super::FileDesign;
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};

    let source = Arc::new(Source::default());
    let folder = Location {
        source: source.clone(),
        path: "/work".into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1120.), px(480.)));
    cx.run_until_parked();
    let first = Arc::<Path>::from(Path::new("/work/отчёт-000.txt"));
    let second = Arc::<Path>::from(Path::new("/work/отчёт-001.txt"));
    let third = Arc::<Path>::from(Path::new("/work/отчёт-002.txt"));
    pane.update(cx, |p, cx| {
        p.set_active(true, cx);
        p.select(0, cx);
        p.mark(cx);
        p.select(1, cx);
    });
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for design in [
            FileDesign::Explorer,
            FileDesign::Finder,
            FileDesign::Classic,
        ] {
            pane.update(cx, |p, cx| p.set_design(Some(design), cx));
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                Theme::change(mode, Some(win), cx);
                win.render_frame(cx);
                let classic = design == FileDesign::Classic;
                assert_eq!(win.try_find("list-mode").is_some(), classic);
                let fields = pane
                    .read(cx)
                    .set()
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.visible);
                let mut end = None;
                for (ix, _) in fields {
                    let header = aligned_cell(win, &first, ix);
                    assert_eq!(header, aligned_cell(win, &second, ix));
                    end = Some(header.right());
                }
                let controls = win
                    .find(if classic { "list-mode" } else { "columns-menu" })
                    .bounds();
                assert!((end.unwrap() - controls.left()).abs() <= px(1.));
                let p = pane.read(cx);
                assert_eq!(p.current().unwrap().path, second.as_ref());
                assert_eq!(p.selected_items()[0].path, first.as_ref());
                let stripe =
                    cx.theme()
                        .foreground
                        .opacity(if cx.theme().is_dark() { 0.055 } else { 0.045 });
                let center = win
                    .find(third.clone())
                    .bounds()
                    .scale(win.scale_factor())
                    .center();
                let band = win.painted_quads().iter().any(|q| {
                    q.bounds.contains(&center)
                        && q.content_mask.bounds.contains(&center)
                        && q.background.as_solid() == Some(stripe)
                });
                assert_eq!(band, design == FileDesign::Finder);
            })
            .unwrap();
        }
    }
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
async fn detailed_columns_fill_the_pane_and_track_their_headers(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let folder = Location {
        source: source.clone(),
        path: "/work".into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    let first = Arc::<Path>::from(Path::new("/work/отчёт-000.txt"));
    let mut previous = px(0.);
    for (width, customize) in [(684., false), (940., false), (1440., false), (1440., true)] {
        if customize {
            pane.update(cx, |p, cx| {
                let mut settings = p.columns().clone();
                settings.remote.pin_name = false;
                settings.remote.fields[1].visible = false;
                settings.remote.set_width("size", 128);
                settings.remote.move_field(3, 0);
                p.set_columns(settings, cx);
            });
        }
        cx.simulate_window_resize(window, size(px(width), px(480.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("column-scroll").is_none());
            let set = pane.read(cx).set();
            let mut end = None;
            let mut name = px(0.);
            let mut widest = px(0.);
            for (ix, field) in set.fields.iter().enumerate() {
                if !field.visible {
                    assert!(win.try_find(("column", ix)).is_none());
                    continue;
                }
                let header = aligned_cell(win, &first, ix);
                if let Some(end) = end {
                    assert_eq!(header.left(), end);
                }
                end = Some(header.right());
                if customize && field.id == "size" {
                    assert_eq!(header.size.width, px(128.));
                } else if width == 684. {
                    assert!(header.size.width >= px(f32::from(field.width) * 0.8 - 1.));
                } else {
                    assert!(
                        header.size.width > px(f32::from(field.width)),
                        "{}",
                        field.id
                    );
                }
                if field.id == "name" {
                    name = header.size.width;
                } else {
                    widest = widest.max(header.size.width);
                }
            }
            assert!(name > widest);
            if !customize {
                assert!(name > previous);
                assert_eq!(set, &ColumnSet::new(true));
                previous = name;
            }
            let controls = win.find("list-mode").bounds();
            assert!(
                (end.unwrap() - controls.left()).abs() <= px(1.),
                "{end:?} {controls:?}"
            );
        })
        .unwrap();
    }
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
async fn headers_resize_sort_and_move_without_reading_the_remote_again(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let folder = Location {
        source: source.clone(),
        path: "/work".into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(920.), px(480.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.mark(cx);
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("modified", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.set().sort[0].id, "modified");
        assert!(p.entries[0].path.ends_with("отчёт-199.txt"));
        assert!(p.current().unwrap().path.ends_with("отчёт-000.txt"));
        assert_eq!(p.selected_items()[0].path, p.current().unwrap().path);
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click_with_modifiers(
            "extension",
            Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        win.render_frame(cx);
        let start = win.find(("resize-field", 2usize)).bounds().center();
        win.drag(start, start + point(px(65.), px(0.)), cx);
        win.render_frame(cx);
        let end = win.find(("resize-field", 2usize)).bounds().center();
        assert!(
            (end.x - start.x - px(65.)).abs() <= px(1.),
            "{start:?} {end:?}"
        );
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.set().sort[0].id, "modified");
        assert_eq!(p.set().sort[1].id, "extension");
        assert!(
            p.columns.remote.fields[2].width > 90,
            "{:?}",
            p.columns.remote.fields[2]
        );
        assert_eq!(p.columns.local.fields[2].width, 90);
    });
    // A plain click discards the previous date order, even for an entire
    // remote listing where every file has the same extension and owner.
    for column in ["extension", "owner"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(column, cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, _| {
            assert_eq!(p.set().sort[0].id, column);
            assert!(p.entries[0].path.ends_with("отчёт-000.txt"));
            assert_eq!(p.selected_items()[0].path, p.current().unwrap().path);
        });
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.drag_to("size", "extension", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| assert_eq!(p.set().fields[1].id, "size"));
    cx.simulate_window_resize(window, size(px(380.), px(420.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let fixed = win.find("name").bounds();
        let moving = win.find("size").bounds();
        win.scroll(
            "column-scroll",
            ScrollDelta::Pixels(point(px(-140.), px(0.))),
            cx,
        );
        win.render_frame(cx);
        assert_eq!(fixed, win.find("name").bounds());
        assert!(win.find("size").bounds().left() < moving.left());
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert!(p.table.detail_scroll.offset().x < px(0.))
    });
    // Include a single long name between width samples.
    pane.update(cx, |p, cx| {
        p.entries.extend(
            (0..400).map(|i| Entry::posix(format!("/work/{i}").into(), Kind::File, Some(0))),
        );
        p.entries[201].path = format!("/work/{}.txt", "Архив отчётов ".repeat(9)).into();
        cx.notify();
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.double_click(("resize-field", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert!(p.set().fields[0].width > 400);
        assert!(p.current().unwrap().path.ends_with("отчёт-000.txt"));
    });
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
async fn brief_rows_fill_down_and_follow_the_cursor_through_resize_and_back(
    cx: &mut TestAppContext,
) {
    let source = Arc::new(Source::default());
    let folder = Location {
        source: source.clone(),
        path: "/work".into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(570.), px(420.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.mark(cx);
        let mut settings = ColumnSettings::default();
        settings.remote.brief_width = 150;
        p.set_columns(settings, cx);
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("list-mode", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let path = |i| Arc::<Path>::from(Path::new(&format!("/work/отчёт-{i:03}.txt")));
    let rows = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let rows = pane.read(cx).table.brief_rows.get();
            assert!(rows >= 3);
            let first = win.find(path(0)).bounds();
            let lower = win.find(path(1)).bounds();
            let right = win.find(path(rows)).bounds();
            assert_eq!(first.top(), right.top());
            assert_eq!(first.left(), lower.left());
            assert!(lower.top() > first.top() && right.left() >= first.right());
            assert!(win.find_all(path(199)).is_empty());
            rows
        })
        .unwrap();
    pane.update(cx, |p, cx| {
        p.extend_side(true, cx);
        assert_eq!(p.current().unwrap().path, path(rows).as_ref());
        assert_eq!(p.marked.len(), rows + 1);
        p.extend_side(false, cx);
        assert_eq!(p.marked.len(), 1);
        p.page(true, true, cx);
        let page = p.brief_page_size();
        assert!(page > rows);
        assert_eq!(p.current().unwrap().path, path(page).as_ref());
        assert_eq!(p.marked.len(), page + 1);
        p.page(false, true, cx);
        assert_eq!(p.marked.len(), 1);
        p.navigate_side(true, cx);
        assert_eq!(p.current().unwrap().path, path(rows).as_ref());
        p.navigate_side(false, cx);
        assert_eq!(p.current().unwrap().path, path(0).as_ref());
        for _ in 0..5 {
            p.navigate_side(true, cx);
        }
    });
    cx.run_until_parked();
    let saved = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let p = pane.read(cx);
            assert!(p.table.brief_scroll.offset().x < px(0.));
            let target = win.find(path(rows * 5)).bounds();
            assert!(
                target.left() >= px(0.) && target.right() <= px(570.),
                "{target:?}"
            );
            p.position()
        })
        .unwrap();
    pane.update(cx, |p, cx| {
        for _ in 0..6 {
            p.navigate_side(false, cx);
        }
        assert!(p.on_parent());
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(pane.read(cx).table.brief_scroll.offset().x, px(0.));
    })
    .unwrap();
    pane.update(cx, |p, cx| p.restore_position(saved.clone(), cx));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(pane.read(cx).position(), saved);
        assert!(win.find(path(rows * 5)).visible());
    })
    .unwrap();
    pane.update(cx, |p, cx| {
        p.step(isize::MAX, cx);
    });
    cx.run_until_parked();
    for height in [420., 535.] {
        cx.simulate_window_resize(window, size(px(410.), px(height)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let last = win.find(path(199)).bounds();
            assert!(
                last.left() >= px(0.) && last.right() <= px(410.),
                "{last:?}"
            );
        })
        .unwrap();
    }
    pane.update(cx, |p, cx| {
        p.set_navigation(Navigation::Columns, cx);
        assert!(!p.brief());
        p.set_navigation(Navigation::Panels, cx);
        assert!(p.brief());
        p.toggle_brief(cx);
        assert!(!p.brief());
        assert_eq!(p.current().unwrap().path, path(199).as_ref());
        assert_eq!(p.selected_items()[0].path, path(0).as_ref());
        p.mark_mask("отчёт-01?.txt", true, cx);
        assert_eq!(p.marked.len(), 11);
        p.invert_marks(cx);
        assert_eq!(p.marked.len(), 189);
        p.mark_mask("*", false, cx);
        assert!(p.marked.is_empty());
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(path(199)).bounds().bottom() <= px(535.));
    })
    .unwrap();
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
async fn brief_keeps_sort_headers_and_only_widens_columns_with_long_names(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let folder = Location {
        source: source.clone(),
        path: "/work".into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(880.), px(480.)));
    cx.run_until_parked();
    let headers = |win: &gpui_kit::Window| {
        ["name", "extension", "size", "modified"].map(|id| win.find(id).bounds())
    };
    let detail = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            headers(win)
        })
        .unwrap();
    let long = Arc::<Path>::from(Path::new(&format!(
        "/work/{}_2026.txt",
        "Большой отчёт ".repeat(12)
    )));
    pane.update(cx, |p, cx| {
        p.entries[0].path = long.to_path_buf();
        p.step(1, cx);
        p.set_brief(true, cx);
    });
    cx.run_until_parked();
    let next = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(headers(win), detail);
            let viewport = win.find("brief-files").bounds();
            let wide = win.find(long.clone()).bounds();
            assert_eq!(wide.left(), viewport.left());
            assert!(
                wide.size.width > viewport.size.width,
                "{wide:?} {viewport:?}"
            );
            let p = pane.read(cx);
            let next = Arc::<Path>::from(p.entries[p.table.brief_rows.get()].path.as_path());
            assert!(win.find(next.clone()).bounds().size.width < viewport.size.width);
            win.scroll(
                "brief-files",
                ScrollDelta::Pixels(point(px(-160.), px(0.))),
                cx,
            );
            next
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(long.clone()).bounds().left() < win.find("brief-files").bounds().left());
        assert_eq!(headers(win), detail);
    })
    .unwrap();
    pane.update(cx, |p, cx| p.navigate_side(true, cx));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let vp = win.find("brief-files").bounds();
        let row = win.find(next).bounds();
        assert!(
            row.left() >= vp.left() && row.right() <= vp.right() + px(1.),
            "{row:?} {vp:?}"
        );
    })
    .unwrap();
    pane.update(cx, |p, cx| p.navigate_side(false, cx));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find(long.clone()).bounds().left(),
            win.find("brief-files").bounds().left()
        );
        win.click("extension", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.set().sort[0].id, "extension");
        assert_eq!(p.current().unwrap().path, long.as_ref());
    });
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
async fn large_listing_virtualizes_columns_in_both_directions(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let folder = Location {
        source: source.clone(),
        path: "/large".into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.entries.len(), 10_000);
        p.set_brief(true, cx);
    });
    cx.run_until_parked();
    for (width, height) in [
        (760., 480.),
        (800., 600.),
        (1280., 800.),
        (1920., 1080.),
        (1707., 960.),
    ] {
        cx.simulate_window_resize(window, size(px(width), px(height)));
        cx.run_until_parked();
        for end in [true, false] {
            let item = pane.update(cx, |p, cx| {
                p.step(if end { isize::MAX } else { -isize::MAX }, cx);
                if !end {
                    p.step(1, cx);
                }
                Arc::<Path>::from(p.current().unwrap().path.as_path())
            });
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let viewport = win.find("brief-files").bounds();
                let bounds = win.find(item).bounds();
                assert!(
                    bounds.left() >= viewport.left() - px(1.)
                        && bounds.right() <= viewport.right() + px(1.),
                    "{bounds:?} {viewport:?}"
                );
                assert!(
                    win.find_all(Arc::<Path>::from(Path::new("/large/отчёт-5000.txt")))
                        .is_empty()
                );
            })
            .unwrap();
        }
    }
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
async fn column_editor_commits_named_sets_only_after_confirmation(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let folder = Location {
        source: source.clone(),
        path: "/work".into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    cx.run_until_parked();
    let action = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match id {
                "open" => pane.update(cx, |p, cx| p.edit_columns(win, cx)),
                "type" => win.input("Работа", cx),
                "wider" => win.click(("columns.editor.wider", 1usize), cx),
                "first" => {
                    win.press("down", cx);
                    win.press("enter", cx);
                }
                _ => win.click(id, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    for key in [
        "columns-menu",
        "first",
        "wider",
        "preset-name",
        "type",
        "preset-save",
        "ok",
    ] {
        action(cx, key);
    }
    pane.update(cx, |p, _| {
        assert_eq!(p.columns.remote.fields[1].width, 73);
        assert_eq!(p.columns.local.fields[1].width, 65);
        assert_eq!(p.columns.named.get("Работа"), Some(&p.columns.remote));
    });
    for key in ["open", "reset-columns", "cancel"] {
        action(cx, key);
    }
    pane.update(cx, |p, _| assert_eq!(p.columns.remote.fields[1].width, 73));
    for key in ["open", "columns.editor.local", "preset-load", "first", "ok"] {
        action(cx, key);
    }
    pane.update(cx, |p, _| assert_eq!(p.columns.local, p.columns.remote));
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}
