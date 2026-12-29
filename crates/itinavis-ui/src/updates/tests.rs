use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

#[gpui_kit::test]
async fn title_bar_and_about_share_the_available_release(cx: &mut gpui_kit::TestAppContext) {
    use crate::{bind_keys, menus::Item};
    use gpui_kit::{AppContext, component::WindowExt, px, size, test::TestWindowExt};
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
        cx.set_global(UpdateState::Available(update(MSI).into()));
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
    cx.update_window(window, |_, win, cx| win.click("install-update", cx))
        .unwrap();
    cx.run_until_parked();
    // A scheduled check must not replace the version being confirmed.
    cx.update(notification::scheduled_check);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("confirm-update-notes").visible());
        assert!(matches!(
            cx.global::<UpdateState>(),
            UpdateState::Available(_)
        ));
        win.click("cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("confirm-update-notes").is_none());
        assert!(matches!(
            cx.global::<UpdateState>(),
            UpdateState::Available(_)
        ));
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
        assert!(win.find("about-repository").visible());
        win.click("about-repository", cx);
        assert!(win.try_find("about-release").is_none());
        assert!(win.find("update-notes").visible());
        win.click("about-update", cx);
    })
    .unwrap();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/Vitalick/itinavis")
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("confirm-update-notes").visible());
        // Simulate a fresh offer from another window before pressing Install.
        let replacement = std::sync::Arc::new(update(MSI));
        cx.set_global(UpdateState::Available(replacement.clone()));
        win.click("ok", cx);
        assert!(
            matches!(cx.global::<UpdateState>(), UpdateState::Available(offer)
            if std::sync::Arc::ptr_eq(offer, &replacement))
        );
        cx.set_global(UpdateState::Manual(
            Version::new(42, 10, 0),
            ReleaseNotes::GitHub("Release notes".into()),
        ));
        cx.refresh_windows();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("about-update").is_none());
        assert!(win.try_find("install-update").is_none());
        assert!(
            win.find("manual-update").bounds().right() <= win.find("search.files").bounds().left()
        );
        assert!(win.find("about-release").visible());
        assert!(win.find("update-notes").visible());
        cx.set_global(UpdateState::Unavailable("update.check_error"));
        cx.refresh_windows();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("manual-update").is_none());
        assert!(win.try_find("update-notes").is_none());
        assert!(win.try_find("install-update").is_none());
        assert!(win.find("about-repository").visible());
        assert!(win.find("about-release").visible());
        cx.set_global(UpdateState::Unavailable("update.profile_in_bundle"));
        cx.refresh_windows();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("check-updates").visible());
        assert!(win.try_find("about-update").is_none());
        assert!(win.try_find("about-release").is_none());
        assert!(win.try_find("manual-update").is_none());
        assert!(win.try_find("install-update").is_none());
        cx.set_global(UpdateState::Failed {
            version: Some(Version::new(42, 10, 0)),
            has_github_release: false,
            message: "update.invalid",
        });
        cx.refresh_windows();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("error-release").visible());
        assert!(win.find("about-release").visible());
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
        win.close_dialog(cx);
        notification::check_at_startup(Some(env!("CARGO_PKG_VERSION").parse().unwrap()), cx);
        win.render_frame(cx);
        assert!(win.find("dismiss-installed").visible());
        win.click("dismiss-installed", cx);
        assert!(cx.try_global::<UpdateState>().is_none());
        notification::set_automatic_checks(false, cx);
        workspace.update(cx, |w, cx| w.perform(Item::CheckUpdates, win, cx));
        win.render_frame(cx);
        assert!(win.find("check-updates").visible());
        assert!(cx.try_global::<UpdateState>().is_none());
        win.press("escape", cx);
        notification::check_at_startup(Some(Version::new(42, 0, 0)), cx);
        win.render_frame(cx);
        assert!(win.try_find("dismiss-installed").is_none());
        assert!(win.find("retry-update").visible());
    })
    .unwrap();
}

const MSI: &str = "x86_64-pc-windows-msvc.msi";

#[test]
fn release_notes_preserve_github_formatting_and_fall_back_to_english_on_the_site() {
    let body = "    example.txt\n\n- English\n- Русский\n";
    let github = ReleaseNotes::GitHub(body.into());
    let website = ReleaseNotes::Website {
        en: "New tabs".into(),
        ru: "  ".into(),
        zh: String::new(),
    };
    for locale in ["ru", "en", "zh-CN"] {
        assert_eq!(github.text(locale), body);
        assert_eq!(website.text(locale), "New tabs");
    }
}

#[test]
fn a_website_only_failure_does_not_link_to_an_unknown_github_tag() {
    let version = Version::new(42, 10, 0);
    for has_github_release in [false, true] {
        let state = notification::UpdateState::Failed {
            version: Some(version.clone()),
            has_github_release,
            message: "update.download_error",
        };
        assert_eq!(
            state.github_version(),
            has_github_release.then_some(&version)
        );
    }
}

fn target(suffix: &'static str) -> Installation {
    Installation {
        launcher: "app".into(),
        suffix,
    }
}

fn update(suffix: &'static str) -> Update {
    Update {
        target: target(suffix),
        version: Version::new(42, 10, 0),
        size: 7,
        signature: vec![0; 64],
        source: Source::GitHub,
        notes: ReleaseNotes::GitHub("Changes\nИзменения\n".repeat(12)),
        mirror: false,
    }
}

#[test]
fn rejects_versions_other_than_newer_stable_builds_in_the_worker() {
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
fn invalid_and_truncated_updates_leave_the_launcher_intact() {
    let dir = tempfile::tempdir().unwrap();
    let mut update = update(MSI);
    update.target.launcher = dir.path().join("old");
    fs::write(&update.target.launcher, b"old").unwrap();
    assert_eq!(
        update.stage(&b"package"[..], KEY, |_| {}).err(),
        Some("update.invalid")
    );
    assert_eq!(
        update.stage(&b"abc"[..], KEY, |_| {}).err(),
        Some("update.download_error")
    );
    assert_eq!(fs::read(&update.target.launcher).unwrap(), b"old");
}
