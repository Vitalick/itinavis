use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

#[gpui_kit::test]
async fn title_bar_and_about_share_the_available_release(cx: &mut gpui_kit::TestAppContext) {
    use crate::{bind_keys, menus::Item};
    use gpui_kit::{AppContext, px, size, test::TestWindowExt};
    use itinavis_files::{LocalFiles, Location};
    use notification::UpdateState;

    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: std::sync::Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            cx.set_global(UpdateState::Current);
            Workspace::workspace_window(folder, cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("install-update").is_none());
        let update = select("v42.10.0", "x86_64-pc-windows-msvc.msi").unwrap();
        cx.set_global(UpdateState::Available(update));
        cx.refresh_windows();
    })
    .unwrap();
    for width in [760., 960., 1280.] {
        cx.simulate_window_resize(window, size(px(width), px(580.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let install = win.find("install-update").bounds();
            assert!(win.try_find("installed-version").is_none());
            assert!(install.right() <= win.find("search.files").bounds().left());
            assert!(
                win.find("window-new").bounds().right() <= px(width),
                "{width}"
            );
        })
        .unwrap();
    }
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| w.perform(Item::About, win, cx));
        win.render_frame(cx);
        let version = win.find("about-version");
        assert_eq!(version.role(), Some(gpui_kit::Role::Label));
        assert_eq!(
            version.value(),
            Some(concat!("Itinavis ", env!("CARGO_PKG_VERSION")))
        );
        assert!(win.find("check-updates").visible());
        assert!(win.find("about-update").visible());
        cx.set_global(UpdateState::Current);
        cx.refresh_windows();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("about-update").is_none());
        assert!(win.try_find("install-update").is_none());
        assert!(win.find("check-updates").visible());
    })
    .unwrap();
}

fn select(tag: &str, suffix: &'static str) -> Option<Update> {
    let release = Release {
        tag_name: tag.into(),
        draft: false,
        prerelease: false,
        assets: [
            "x86_64-pc-windows-msvc.portable.zip",
            "x86_64-pc-windows-msvc.msi",
            "x86_64-unknown-linux-gnu.AppImage",
            "aarch64-apple-darwin.dmg",
        ]
        .into_iter()
        .flat_map(|platform| {
            ["", ".sig"].map(|end| Asset {
                name: format!("Itinavis-42.10.0-stable-{platform}{end}"),
                size: 7,
            })
        })
        .collect(),
    };
    release.select(Installation {
        launcher: "app".into(),
        suffix,
    })
}

#[test]
fn selects_exact_package_for_a_new_stable_version() {
    for suffix in [
        "x86_64-pc-windows-msvc.portable.zip",
        "x86_64-pc-windows-msvc.msi",
        "x86_64-unknown-linux-gnu.AppImage",
        "aarch64-apple-darwin.dmg",
    ] {
        let update = select("v42.10.0", suffix).unwrap();
        assert_eq!(update.target.suffix, suffix);
        assert!(update.signed);
        assert_eq!(update.size, 7);
    }
    assert!(select("v42.10.0", "aarch64-unknown-linux-gnu.AppImage").is_none());
    for version in [
        env!("CARGO_PKG_VERSION"),
        "0.0.1",
        "99.0.0-preview",
        "../99.0.0",
        "99.0.0+build",
    ] {
        assert!(newer(version).is_none());
    }
}

#[test]
fn verification_binds_the_final_bytes_and_name_to_the_pinned_key() {
    let key = Ed25519KeyPair::from_seed_unchecked(&[23; 32]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("download");
    fs::write(&file, b"abc").unwrap();
    let sig =
        key.sign(b"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  test.msi\n");
    let check = |name, key: &[u8]| verify(&File::open(&file).unwrap(), name, sig.as_ref(), key);
    check("test.msi", key.public_key().as_ref()).unwrap();
    assert!(check("test.msi", KEY).is_err());
    assert!(check("other.msi", key.public_key().as_ref()).is_err());
    fs::write(&file, b"abd").unwrap();
    assert!(check("test.msi", key.public_key().as_ref()).is_err());
}

#[test]
fn missing_invalid_and_truncated_updates_leave_the_launcher_intact() {
    let dir = tempfile::tempdir().unwrap();
    let mut update = select("v42.10.0", "x86_64-pc-windows-msvc.msi").unwrap();
    update.target.launcher = dir.path().join("old");
    fs::write(&update.target.launcher, b"old").unwrap();
    update.signed = false;
    assert_eq!(update.download().err(), Some("update.unsigned"));
    assert_eq!(
        update.stage(&b"package"[..], vec![0; 64]).err(),
        Some("update.invalid")
    );
    assert_eq!(
        update.stage(&b"abc"[..], vec![0; 64]).err(),
        Some("update.download_error")
    );
    assert_eq!(fs::read(&update.target.launcher).unwrap(), b"old");
}
