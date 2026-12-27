use crate::{ColumnSet, FileDesign, FileLayout, FilePane, PaneOptions};
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, TestAppContext, px, size, test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use std::{fs, path::Path, sync::Arc};

async fn open(
    path: &Path,
    design: FileDesign,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<FilePane>) {
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: path.into(),
    };
    let options = PaneOptions {
        design,
        ..Default::default()
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, options, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1050.), px(680.)));
    cx.run_until_parked();
    (window, pane)
}

#[test]
fn legacy_listing_settings_still_open_in_the_list_and_icons_round_trip() {
    let mut set: ColumnSet = serde_json::from_str(r#"{"brief":true}"#).unwrap();
    assert!(set.brief);
    assert_eq!(set.layout, FileLayout::List);
    set.brief = false;
    for layout in [
        FileLayout::SmallIcons,
        FileLayout::LargeIcons,
        FileLayout::Gallery,
    ] {
        set.layout = layout;
        let json = serde_json::to_string(&set).unwrap();
        assert_eq!(serde_json::from_str::<ColumnSet>(&json).unwrap(), set);
    }
}

#[gpui_kit::test]
async fn icon_grid_reflows_keeps_marks_scrolls_and_opens_folders(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("albums");
    fs::create_dir(&folder).unwrap();
    for i in 0..120 {
        fs::write(dir.path().join(format!("{i:03}.txt")), b"sample").unwrap();
    }
    let first = Arc::<Path>::from(folder.as_path());
    let last = Arc::<Path>::from(dir.path().join("119.txt"));
    let (window, pane) = open(dir.path(), FileDesign::Explorer, cx).await;
    pane.update(cx, |p, cx| p.set_layout(FileLayout::SmallIcons, cx));
    cx.run_until_parked();
    let compact = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("parent-row").is_none());
            assert_eq!(pane.read(cx).current().unwrap().path, folder);
            assert!(win.try_find(last.clone()).is_none());
            win.click(first.clone(), cx);
            let stride = pane.read(cx).table.tiles.stride.get();
            assert!(stride > 2);
            pane.update(cx, |p, cx| {
                assert_eq!(p.current().unwrap().path, folder);
                p.step_vertical(true, true, cx);
                assert_eq!(p.current().unwrap().path, p.entries[stride].path);
                assert_eq!(p.selected_items().len(), stride + 1);
                p.navigate_side(true, cx);
                assert_eq!(p.current().unwrap().path, p.entries[stride + 1].path);
                p.set_layout(FileLayout::LargeIcons, cx);
            });
            stride
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        pane.update(cx, |p, cx| {
            assert!(p.table.tiles.stride.get() < compact);
            assert_eq!(p.selected_items().len(), compact + 1);
            p.step(isize::MAX, cx);
        });
        win.render_frame(cx);
        assert!(win.find(last.clone()).visible());
        assert!(win.try_find(first.clone()).is_none());
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(365.), px(400.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(last).visible());
        pane.update(cx, |p, cx| p.step(isize::MIN, cx));
        win.render_frame(cx);
        win.double_click(first, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(pane.read(cx).folder.path, folder));
}

#[gpui_kit::test]
async fn parent_tile_follows_style_and_keyboard_cursor(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("albums");
    fs::create_dir(&child).unwrap();
    fs::write(dir.path().join("readme.txt"), b"sample").unwrap();
    let (window, pane) = open(dir.path(), FileDesign::Classic, cx).await;
    for layout in [
        FileLayout::SmallIcons,
        FileLayout::LargeIcons,
        FileLayout::Gallery,
    ] {
        if !layout.available() {
            continue;
        }
        for design in [FileDesign::Explorer, FileDesign::Finder, FileDesign::Places] {
            cx.update_window(window, |_, win, cx| {
                pane.update(cx, |p, cx| {
                    p.set_design(None, cx);
                    p.set_layout(layout, cx);
                    p.step(isize::MIN, cx);
                    assert!(p.on_parent());
                });
                win.render_frame(cx);
                assert!(win.find("parent-row").visible());
                pane.update(cx, |p, cx| p.set_design(Some(design), cx));
                win.render_frame(cx);
                assert!(win.try_find("parent-row").is_none());
                assert!(win.find(Arc::<Path>::from(child.as_path())).visible());
                pane.update(cx, |p, cx| {
                    assert_eq!(p.current().unwrap().path, child);
                    assert_eq!(p.tile_cursor(), 0);
                    p.navigate_side(false, cx);
                    assert!(!p.on_parent());
                    p.navigate_side(true, cx);
                    assert_eq!(p.tile_cursor(), 1);
                    p.step(isize::MIN, cx);
                    p.open(cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
            pane.update(cx, |p, cx| {
                assert_eq!(p.folder.path, child);
                assert!(!p.on_parent() && p.current().is_none());
                assert!(p.can_parent());
                p.parent(cx);
            });
            cx.run_until_parked();
            cx.update(|cx| assert_eq!(pane.read(cx).folder.path, dir.path()));
        }
    }
}

#[gpui_kit::test]
async fn restored_gallery_and_finder_controls_follow_viewer_availability(cx: &mut TestAppContext) {
    use itinavis_plugins::{Plugin, enabled};
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("report.txt"), b"sample").unwrap();
    let (window, pane) = open(dir.path(), FileDesign::Finder, cx).await;
    let viewer = enabled(Plugin::Viewer);
    pane.update(cx, |p, cx| {
        let mut settings = p.columns().clone();
        settings.local.layout = FileLayout::Gallery;
        p.set_columns(settings, cx);
        p.step(1, cx);
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(pane.read(cx).columns().local.layout, FileLayout::Gallery);
        assert_eq!(
            pane.read(cx).layout(),
            if viewer {
                FileLayout::Gallery
            } else {
                FileLayout::List
            }
        );
        for id in ["files.view.gallery", "gallery-strip", "browser-preview"] {
            assert_eq!(win.try_find(id).is_some(), viewer, "{id}");
        }
        assert_eq!(pane.read(cx).table.tiles.preview.is_some(), viewer);
        // Tree follows Gallery. Filtering the segmented control must not
        // leave its indices pointing at the original, longer list.
        win.click("navigation.mode.tree", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(pane.read(cx).navigation(), crate::Navigation::Tree));
}

#[gpui_kit::test]
async fn gallery_decodes_selected_picture_reuses_it_and_releases_it_on_exit(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("01.png");
    image::RgbaImage::from_pixel(32, 24, image::Rgba([31, 83, 166, 255]))
        .save(&photo)
        .unwrap();
    for i in 10..42 {
        fs::write(dir.path().join(format!("{i}.txt")), b"sample").unwrap();
    }
    let (window, pane) = open(dir.path(), FileDesign::Finder, cx).await;
    pane.update(cx, |p, cx| p.set_layout(FileLayout::Gallery, cx));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("gallery-strip").visible());
        assert!(win.try_find("parent-row").is_none());
        assert_eq!(pane.read(cx).table.tiles.preview.as_ref().unwrap().0, photo);
        win.click(Arc::<Path>::from(photo.as_path()), cx);
        win.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("preview-scale").visible());
        assert!(
            win.find("gallery-preview").bounds().bottom()
                <= win.find("gallery-strip").bounds().top()
        );
        let id = pane
            .read(cx)
            .table
            .tiles
            .preview
            .as_ref()
            .unwrap()
            .1
            .entity_id();
        pane.update(cx, |p, cx| p.set_design(Some(FileDesign::Classic), cx));
        win.render_frame(cx);
        assert_eq!(
            pane.read(cx)
                .table
                .tiles
                .preview
                .as_ref()
                .unwrap()
                .1
                .entity_id(),
            id
        );
        pane.update(cx, |p, cx| p.step(isize::MAX, cx));
        win.render_frame(cx);
        assert!(
            win.find(Arc::<Path>::from(dir.path().join("41.txt")))
                .visible()
        );
        pane.update(cx, |p, cx| p.set_brief(true, cx));
        win.render_frame(cx);
        assert!(pane.read(cx).brief());
        assert!(pane.read(cx).table.tiles.preview.is_none());
        assert!(win.try_find("gallery-strip").is_none());
    })
    .unwrap();
}
