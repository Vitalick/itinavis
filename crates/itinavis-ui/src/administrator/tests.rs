use super::{Desktop, Target, active, window_title};
use crate::{Arc, LocalFiles, Location, Workspace};
use gpui_kit::component::WindowExt;
use gpui_kit::{AppContext, TestAppContext, Window, test::TestWindowExt};

#[test]
fn system_token_controls_the_title_and_provider_errors_stay_local() {
    let path = Location {
        source: Arc::new(LocalFiles),
        path: r"C:\test".into(),
    };
    assert!(path.local_access_denied(&std::io::ErrorKind::PermissionDenied.into()));
    assert!(!path.local_access_denied(&std::io::ErrorKind::NotFound.into()));
    assert!(
        !path
            .at(r"\\server\share\x".into())
            .local_access_denied(&std::io::ErrorKind::PermissionDenied.into())
    );
    assert!(
        !crate::remote::channels::terminal_location()
            .at(path.path)
            .local_access_denied(&std::io::ErrorKind::PermissionDenied.into())
    );
    assert_eq!(window_title().contains("Administrator"), active());
}

fn check_badge(win: &mut Window, cx: &mut gpui_kit::App) {
    win.render_frame(cx);
    assert_eq!(win.try_find("administrator-badge").is_some(), active());
}

#[gpui_kit::test]
async fn restart_preserves_the_requesting_window_and_resumes_only_the_exact_file(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let nested = folder.at(temp.path().join("Пример"));
    let file = nested.path.join("конфигурация.txt");
    std::fs::create_dir(&nested.path).unwrap();
    std::fs::write(&file, b"plain text").unwrap();
    let (main, _primary) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let (handle, child) = cx
        .update(|cx| Workspace::workspace_window(nested.clone(), cx))
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(main, |_, win, cx| check_badge(win, cx))
        .unwrap();
    cx.update_window(handle, |_, win, cx| {
        check_badge(win, cx);
        child.update(cx, |w, cx| {
            assert!(w.desktop_blocker(cx).is_none());
            w.update_pane(cx, |p, cx| p.reload_selecting(file.clone(), cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    let desktop = cx
        .update_window(handle, |_, win, cx| {
            child.update(cx, |w, cx| {
                assert_eq!(w.active_pane(cx).selected_file_path(), Some(file.as_path()));
                let target = Target::View(file.clone());
                let layout = w.restart_snapshot(target.folder().unwrap(), cx).unwrap();
                let data = serde_json::to_vec(&Desktop {
                    workspace: None,
                    layout,
                    target,
                })
                .unwrap();
                let desktop: Desktop = serde_json::from_slice(&data).unwrap();
                assert_eq!(desktop.layout.restart_folder(), Some(nested.path.as_path()));
                assert_eq!(
                    w.restart_snapshot(temp.path(), cx)
                        .unwrap()
                        .restart_folder(),
                    Some(temp.path())
                );
                w.offer_admin(Target::Folder(nested.path.clone()), win, cx);
                assert_eq!(win.has_active_dialog(cx), !active());
                if !active() {
                    win.close_dialog(cx);
                }
                desktop
            })
        })
        .unwrap();
    cx.update_window(handle, |_, win, cx| {
        child.update(cx, |w, cx| {
            w.restore_desktop(desktop.layout, true, win, cx);
            w.after_restart = Some(desktop.target);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        child.update(cx, |w, cx| {
            w.resume_admin_open(win, cx);
            assert_eq!(w.active_pane(cx).selected_file_path(), Some(file.as_path()));
            assert!(w.preview.is_some());
            assert!(w.after_restart.is_none());
            w.dismiss_preview();
            w.after_restart = Some(Target::Edit(nested.path.join("missing")));
            assert!(!w.resume_admin_open(win, cx));
            assert!(w.editor.is_none());
            w.after_restart = Some(Target::Edit(file.clone()));
            assert!(w.resume_admin_open(win, cx));
        })
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(child.read(cx).editor.is_some()));
}
