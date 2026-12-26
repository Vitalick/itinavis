use super::{FieldKind, Manager, S3Picker, S3Profile, Storage, Store, text};
use crate::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn clear_s3_filter_restores_buckets(cx: &mut TestAppContext) {
    super::super::tests::check_storage_filter(
        cx,
        |command| S3Picker {
            owner: gpui_kit::WeakEntity::new_invalid(),
            generation: 0,
            command,
            kind: FieldKind::Bucket,
            current: String::new(),
            account: None,
            client: None,
            entries: vec![("alpha".into(), None), ("beta".into(), None)],
            next: None,
            seen: Default::default(),
            error: None,
            loading: false,
        },
        |list| &list.command,
    )
    .await;
}

#[gpui_kit::test]
async fn s3_picker_uses_explicit_region_and_confirms_custom_origin_before_query(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let manager = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(dir.path().join("profiles.json")), cx);
            w.update(cx, |w, cx| {
                Manager::dialog(store, w.active, super::super::Page::Account, None, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        manager.update(cx, |m, cx| {
            m.storage.select(
                Some(&Storage::S3 {
                    settings: S3Profile {
                        endpoint: "https://storage.invalid".into(),
                        region: "us-east-1".into(),
                        ..Default::default()
                    },
                    ask: false,
                }),
                win,
                cx,
            );
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("s3.buckets_list.regions", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find_all("clear-command-filter").is_empty());
        win.input(&"no-matching-bucket".repeat(12), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let bounds = win.find("command").bounds();
        let clear = win.find("clear-command-filter").bounds();
        assert!(clear.right() <= bounds.right() && clear.center().x > bounds.center().x);
        win.click("clear-command-filter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find_all("clear-command-filter").is_empty());
        win.input("eu-west-2", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(text(&manager.read(cx).storage.region, cx), "eu-west-2");
        win.click("s3.buckets_list.buckets", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("s3.buckets_list.load").visible());
        win.press("escape", cx);
        manager.update(cx, |m, cx| {
            m.apply_s3_choice(
                FieldKind::Bucket,
                ("chosen".into(), Some("ca-central-1".into())),
                win,
                cx,
            );
            assert_eq!(text(&m.storage.bucket, cx), "chosen");
            assert_eq!(text(&m.storage.region, cx), "ca-central-1");
            m.apply_s3_choice(FieldKind::Profile, ("offline".into(), None), win, cx);
            assert_eq!(text(&m.storage.profile, cx), "offline");
        });
    })
    .unwrap();
}
