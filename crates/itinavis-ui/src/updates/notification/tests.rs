use super::{
    CheckPhase, Checks, DownloadPhase, Duration, Source, UpdateState, Version, check_at_startup,
    check_now, label, restart_result, run_with_progress, set,
};
use gpui_kit::TestAppContext;

#[gpui_kit::test]
fn disabled_checks_allow_only_explicit_requests(cx: &mut TestAppContext) {
    cx.update(|cx| {
        super::set_automatic_checks(false, cx);
        check_at_startup(None, cx);
        super::check_from_menu(cx);
        assert!(cx.try_global::<UpdateState>().is_none());
    });
    cx.run_until_parked();
    cx.background_executor.advance_clock(super::CHECK_INTERVAL);
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(cx.try_global::<UpdateState>().is_none());
        check_now(cx);
        assert!(matches!(
            cx.global::<UpdateState>(),
            UpdateState::Checking(_)
        ));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        set(UpdateState::Current, cx);
        super::set_automatic_checks(true, cx);
        super::scheduled_check(cx);
        assert!(matches!(
            cx.global::<UpdateState>(),
            UpdateState::Checking(_)
        ));
    });
}

#[gpui_kit::test]
fn startup_and_four_hour_ticks_never_interrupt_an_update(cx: &mut TestAppContext) {
    // The test executable is not a packaged installation. An automatic check
    // must finish as unsupported without contacting a production endpoint.
    let advance = |cx: &mut TestAppContext, seconds| {
        cx.background_executor
            .advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
    };
    let checked = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            assert!(matches!(
                cx.global::<UpdateState>(),
                UpdateState::Unavailable("update.unsupported")
            ))
        });
    };
    cx.update(|cx| check_at_startup(None, cx));
    cx.run_until_parked();
    checked(cx);
    for _ in 0..2 {
        cx.update(|cx| set(UpdateState::Current, cx));
        advance(cx, 14_399);
        cx.update(|cx| assert!(matches!(cx.global::<UpdateState>(), UpdateState::Current)));
        advance(cx, 1);
        checked(cx);
    }
    for state in [
        UpdateState::Installed,
        restart_result(Version::new(42, 0, 0)),
        UpdateState::Checking(Checks::default()),
        UpdateState::Downloading(DownloadPhase::Verifying),
    ] {
        let expected = std::mem::discriminant(&state);
        cx.update(|cx| set(state, cx));
        advance(cx, 14_400);
        cx.update(|cx| {
            if cx.global::<UpdateState>().busy() {
                check_now(cx);
            }
            assert_eq!(std::mem::discriminant(cx.global::<UpdateState>()), expected);
        });
    }
    cx.update(|cx| set(UpdateState::Unavailable("update.check_error"), cx));
    advance(cx, 14_400);
    checked(cx);
}

#[gpui_kit::test]
fn progress_tracks_both_sources_and_finishes_after_the_last_event(cx: &mut TestAppContext) {
    cx.update(|cx| {
        set(UpdateState::Checking(Checks::default()), cx);
        run_with_progress(
            cx,
            |report| {
                report((Source::Website, CheckPhase::Releases));
                report((Source::GitHub, CheckPhase::Current));
                report((Source::Website, CheckPhase::PackageSignature));
            },
            |(source, phase), cx| {
                let UpdateState::Checking(checks) = cx.global_mut::<UpdateState>() else {
                    panic!("result published before progress");
                };
                checks.record(source, phase);
            },
            |(), cx| {
                let UpdateState::Checking(checks) = cx.global::<UpdateState>() else {
                    panic!("missing check");
                };
                assert_eq!(
                    checks.message(),
                    format!(
                        "GitHub · {}\n{} · {}",
                        label("update.current"),
                        label("update.alternate_source"),
                        label("update.package_signature")
                    ),
                );
                set(UpdateState::Current, cx);
            },
        );
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(matches!(cx.global::<UpdateState>(), UpdateState::Current)));
}
