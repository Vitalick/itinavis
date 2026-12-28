use super::{Kind, Mode, parse_address};
use crate::{Arc, LocalFiles, Location, Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
#[test]
fn quick_connect_parses_host_without_accepting_passwords() {
    let a = parse_address("dev@host.example:2222").unwrap();
    assert_eq!(
        (a.user.as_str(), a.host.as_str(), a.port, a.kind),
        ("dev", "host.example", 2222, Kind::Ssh(Mode::Terminal))
    );
    let a = parse_address("sftp://dev@[::1]:2200").unwrap();
    assert_eq!(a.kind, Kind::Ssh(Mode::Files));
    assert_eq!(a.host, "::1");
    for bad in [
        "u:p@host",
        "ssh://u:p@host",
        "https://host",
        "host:0",
        "host:70000",
        "a@@b",
    ] {
        assert!(parse_address(bad).is_err());
    }
}

#[gpui_kit::test]
async fn quick_connect_reuses_credentials_and_only_queues_after_review(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1750.), px(860.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.connecting = true;
            w.manage_credentials(win, cx);
        });
        win.render_frame(cx);
        win.click("access-add", cx);
        win.render_frame(cx);
        for (id, text) in [("account-title", "Developer"), ("account-user", "dev")] {
            win.click(id, cx);
            win.input(text, cx);
        }
        win.click("account-save", cx);
        win.render_frame(cx);
        assert!(win.find(("access-row", 0usize)).visible());
        win.click("access-close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("enter-host").visible());
        win.press("alt-r", cx);
        win.input("sftp://host.test:2022", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(w.read(cx).server_queue.is_empty());
        assert_eq!(win.find("ssh.host").value(), Some("host.test"));
        assert_eq!(win.find("ssh.port").value(), Some("2022"));
        win.click("quick-account", cx);
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let account = menu.find_by_label("Developer · dev");
        menu.click(account.path().last().unwrap().clone(), cx);
        win.render_frame(cx);
        assert!(win.try_find("ssh.user").is_none());
        win.click("quick-save", cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    w.update(cx, |w, _| {
        let req = w.server_queue.pop_front().unwrap();
        assert_eq!(req.options.host, "host.test");
        assert_eq!(req.options.user, "dev");
        assert_eq!(req.options.port, 2022);
        assert_eq!(req.prefs.mode, Some(Mode::Files));
        assert!(req.profile.is_some());
    });
}
