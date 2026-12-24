use super::*;
use crate::FileLayout;

#[gpui_kit::test]
async fn rectangle_selects_and_retracts_in_all_file_views(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(640.)));
    cx.run_until_parked();
    for layout in [
        Some(FileLayout::List),
        None,
        Some(FileLayout::SmallIcons),
        Some(FileLayout::LargeIcons),
        Some(FileLayout::Gallery),
    ] {
        pane.update(cx, |p, cx| {
            if let Some(layout) = layout {
                p.set_layout(layout, cx);
            } else {
                p.toggle_brief(cx);
            }
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let item = |name| win.find(Arc::<Path>::from(Path::new(name))).bounds();
            let first = item("/root/alpha");
            let last = item("/root/отчёт1.TXT");
            let start = if pane.read(cx).layout() == FileLayout::List {
                point(last.left() + px(6.), last.bottom() + px(15.))
            } else {
                point(last.right() + px(2.), last.bottom() - px(2.))
            };
            assert!(win.find("entries").bounds().contains(&start));
            let button = MouseButton::Left;
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position: start,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            for (position, count, bytes) in [(first.center(), 4, 7), (last.center(), 1, 4)] {
                win.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(button),
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                let p = pane.read(cx);
                assert_eq!(
                    p.marked.len(),
                    count,
                    "{layout:?} {start:?} to {position:?}"
                );
                assert_eq!(p.marked_size.bytes, bytes);
            }
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position: last.center(),
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: first.center(),
                    pressed_button: Some(button),
                    ..Default::default()
                }),
                cx,
            );
            let p = pane.read(cx);
            assert_eq!(p.marked.len(), 1);
            assert!(p.marked.contains(Path::new("/root/отчёт1.TXT")));
        })
        .unwrap();
    }
}
