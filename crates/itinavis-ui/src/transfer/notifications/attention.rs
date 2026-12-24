use super::*;
use gpui_kit::{QuitMode, WindowOptions, application, assets};

#[test]
#[ignore = "Run alone on a desktop. Opens two temporary windows and switches between them."]
fn native_transfer_attention() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(check_transfer_attention)
        .unwrap()
        .join()
        .unwrap();
}

fn check_transfer_attention() {
    let source_dir = tempfile::tempdir().unwrap();
    let dest_dir = tempfile::tempdir().unwrap();
    fs::write(source_dir.path().join("conflict"), b"new").unwrap();
    fs::write(dest_dir.path().join("conflict"), b"old").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: source_dir.path().into(),
    };
    let target = source.at(dest_dir.path().into());
    let (send, receive) = mpsc::channel();
    application().with_assets(assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        bind_keys(cx);
        let mut settings = crate::Settings::read();
        settings.configured = true;
        settings.restore_layout = false;
        settings.save().unwrap();
        let [first, second] = [false, true].map(|focus| {
            let folder = source.clone();
            gpui_kit::open_window(
                WindowOptions {
                    focus,
                    ..Default::default()
                },
                cx,
                move |win, cx| cx.new(|cx| Workspace::open_workspace(folder, true, win, cx)),
            )
        });
        cx.spawn(async move |cx| {
            let (window, workspace) = first.await.unwrap();
            let (other, _owner) = second.await.unwrap();
            let active = |cx: &mut gpui_kit::AsyncApp, handle| {
                cx.update_window(handle, |_, win, _| win.is_window_active())
                    .unwrap()
            };
            let mut observed = vec![];
            for (foreground, return_to_window) in [(other, true), (other, false), (window, false)] {
                cx.update_window(foreground, |_, win, _| win.activate_window())
                    .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(450))
                    .await;
                let before = active(cx, foreground);
                let mut copy = work(
                    source.clone(),
                    source.source.list(&source.path).unwrap(),
                    Some(target.clone()),
                    TaskAction::Copy,
                );
                copy.options.collision = Collision::Ask;
                cx.update_window(window, |_, win, cx| {
                    workspace.update(cx, |w, cx| w.enqueue(copy, win, cx))
                })
                .unwrap();
                for _ in 0..50 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    if cx.update(|cx| {
                        workspace
                            .read(cx)
                            .transfers
                            .jobs
                            .last()
                            .unwrap()
                            .last_question
                            .is_some()
                    }) {
                        break;
                    }
                }
                let pending = |cx: &mut gpui_kit::AsyncApp| {
                    cx.update(|cx| workspace.read(cx).transfers.attention.pending())
                };
                let waiting = cx.update(|cx| {
                    workspace
                        .read(cx)
                        .transfers
                        .jobs
                        .last()
                        .unwrap()
                        .progress
                        .waiting()
                });
                let signaled = pending(cx);
                let retained = active(cx, foreground);
                if return_to_window {
                    cx.update_window(window, |_, win, _| win.activate_window())
                        .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    cx.update_window(other, |_, win, _| win.activate_window())
                        .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                }
                let still_signaled = pending(cx);
                cx.update_window(window, |_, win, cx| {
                    workspace.update(cx, |w, cx| {
                        w.transfers.jobs.last_mut().unwrap().cancel();
                        w.schedule_transfers(win, cx);
                    })
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                observed.push((
                    before,
                    waiting,
                    signaled,
                    retained,
                    still_signaled,
                    pending(cx),
                ));
            }
            for handle in [window, other] {
                cx.update_window(handle, |_, win, _| win.remove_window())
                    .unwrap();
            }
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            send.send(observed).unwrap();
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert_eq!(
        receive.try_recv().unwrap(),
        [
            (true, true, true, true, false, false),
            (true, true, true, true, true, false),
            (true, true, false, true, false, false),
        ]
    );
    assert_eq!(fs::read(dest_dir.path().join("conflict")).unwrap(), b"old");
}
