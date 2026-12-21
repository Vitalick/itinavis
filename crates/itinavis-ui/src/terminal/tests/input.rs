use super::*;
use gpui_kit::{OperatingSystem, PlatformInfo};

#[gpui_kit::test]
async fn horizontal_shortcuts_reach_only_the_focused_shell(cx: &mut TestAppContext) {
    let term = focused_terminal(cx, OperatingSystem::Mac).await;
    for os in [
        OperatingSystem::Mac,
        OperatingSystem::Windows,
        OperatingSystem::Linux,
    ] {
        cx.set_platform_info(PlatformInfo { os, ..MAC });
        cx.update_window(term.window, |_, win, cx| {
            win.render_frame(cx);
            for (key, mac, other) in [
                ("alt-left", "\x1bb", "\x1b[1;3D"),
                ("alt-right", "\x1bf", "\x1b[1;3C"),
                ("cmd-left", "\x01", ""),
                ("cmd-right", "\x05", ""),
                ("ctrl-left", "\x1b[1;5D", "\x1b[1;5D"),
                ("alt-shift-right", "\x1b[1;4C", "\x1b[1;4C"),
                ("cmd-shift-left", "", ""),
            ] {
                let expected = if os == OperatingSystem::Mac {
                    mac
                } else {
                    other
                };
                win.press(key, cx);
                assert_eq!(
                    term.received.try_recv().ok().as_deref(),
                    (!expected.is_empty()).then_some(expected.as_bytes()),
                    "{os:?} {key}"
                );
                assert!(term.received.is_empty());
                assert!(term.shell.read(cx).focus.is_focused(win));
            }
        })
        .unwrap();
    }
}
