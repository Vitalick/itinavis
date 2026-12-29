use super::*;
use crate::remote::{Destination, Mode, attempt::PendingHandshake};
use gpui_kit::{ElementId, Modifiers, MouseButton, point, test::TestEventExt};

#[gpui_kit::test]
async fn server_drop_opens_ordered_tabs_in_the_inactive_pane(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(PendingHandshake::default()));
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    before.profiles.swap(0, 1);
    before.profiles[0].prefs.double_click = Some(Mode::Files);
    before.defaults.double_click = Some(Mode::Terminal);
    before.profiles[2].prefs.double_click = Some(Mode::Both);
    let saved = catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    let (source, target, anchor) = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| w.split(crate::SplitAxis::Columns, win, cx));
            win.render_frame(cx);
            let w = owner.read(cx);
            let source = w.group(w.active);
            let target = w.layout.neighbor(source).unwrap();
            let anchor = w.groups[&target].active;
            assert_eq!(panel.read(cx).visible_servers(cx), [2, 1, 3]);
            win.click(("server", 1usize), cx);
            win.click_with_modifiers(("server", 2usize), Modifiers::control(), cx);
            win.right_click(("server", 2usize), cx);
            (source, target, anchor)
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("popup-menu").visible());
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let drag = |cx: &mut TestAppContext, from: ElementId, can_drag: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let start = win.find(from).bounds().center();
            let end = win.find(("body", target)).bounds().center();
            let checked = panel.read(cx).store.read(cx).checked.clone();
            win.pointer_down(start, MouseButton::Left, cx);
            assert_eq!(panel.read(cx).store.read(cx).checked, checked);
            win.pointer_move(start + point(px(9.), px(0.)), Some(MouseButton::Left), cx);
            win.pointer_move(end, Some(MouseButton::Left), cx);
            assert_eq!(cx.has_active_drag(), can_drag);
            win.pointer_up(end, MouseButton::Left, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    // Keep requests queued to inspect the requested mode before the handshake.
    owner.update(cx, |w, _| w.connecting = true);
    for (from, modes, can_drag) in [
        (
            ("server", 2usize).into(),
            vec![Mode::Files, Mode::Terminal],
            true,
        ),
        (("server-ssh", 1usize).into(), vec![Mode::Terminal; 2], true),
        (("server-files", 1usize).into(), vec![Mode::Files; 2], true),
        ("server-open-ssh".into(), vec![Mode::Terminal; 2], true),
        ("server-open-files".into(), vec![Mode::Files; 2], true),
        ("server-open-many".into(), vec![], false),
        (("server-both", 1usize).into(), vec![], false),
        // A Both row remains draggable for reordering inside the list.
        (("server", 3usize).into(), vec![], true),
    ] {
        drag(cx, from, can_drag);
        owner.update(cx, |w, _| {
            assert_eq!(w.server_queue.len(), modes.len());
            for (i, request) in w.server_queue.drain(..).enumerate() {
                assert_eq!(request.original.id, [2, 1][i]);
                assert_eq!(request.prefs.mode, Some(modes[i]));
                assert_eq!(request.anchor, anchor);
                assert!(request.target == Destination::Tab);
                assert_eq!(request.follow_previous, i > 0);
            }
        });
    }
    let toggle_third = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click_with_modifiers(("server", 3usize), Modifiers::control(), cx);
        })
        .unwrap();
    };
    toggle_third(cx);
    drag(cx, ("server", 2usize).into(), true);
    cx.update(|cx| {
        assert_eq!(panel.read(cx).store.read(cx).checked, [1, 2, 3].into());
        assert!(owner.read(cx).server_queue.is_empty());
    });
    toggle_third(cx);
    drag(cx, ("server-files", 3usize).into(), true);
    owner.update(cx, |w, _| {
        assert_eq!(w.server_queue.len(), 1);
        let request = w.server_queue.pop_front().unwrap();
        assert_eq!(request.original.id, 3);
        assert_eq!(request.prefs.mode, Some(Mode::Files));
        w.connecting = false;
        assert_eq!(w.group(w.active), source);
    });
    drag(cx, ("server", 2usize).into(), true);
    cx.update(|cx| {
        let w = owner.read(cx);
        assert_eq!(w.group(w.active), target);
        assert_eq!(w.groups[&source].tabs.len(), 1);
        let tabs = &w.groups[&target].tabs;
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs[0], anchor);
        let profiles = tabs
            .iter()
            .filter_map(|id| w.files[id].attempt.as_ref()?.read(cx).profile())
            .collect::<Vec<_>>();
        assert_eq!(profiles, [2, 1]);
        assert_eq!(panel.read(cx).visible_servers(cx), [2, 1, 3]);
        assert_eq!(panel.read(cx).store.read(cx).checked, [1, 2].into());
    });
    assert_eq!(catalog::load(&path).unwrap().profiles, saved.profiles);
}
