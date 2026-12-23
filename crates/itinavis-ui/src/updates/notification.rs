use super::*;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable, button::ButtonVariants, live_region::LiveRegion,
    },
    prelude::FluentBuilder,
    *,
};
use itinavis::label;
use itinavis_ui_components::Button;

// All windows, including an open About dialog, share a single download.
pub(super) enum UpdateState {
    Checking,
    Current,
    Unavailable(&'static str),
    Available(Update),
    Downloading,
    Failed(&'static str),
}

impl Global for UpdateState {}

fn set(state: UpdateState, cx: &mut App) {
    cx.set_global(state);
    cx.refresh_windows();
}

pub(crate) fn check_at_startup(cx: &mut App) {
    if std::env::var_os(FAILURE).is_some() {
        set(UpdateState::Failed("update.install_error"), cx);
    } else {
        check_now(cx);
    }
}

pub(crate) fn check_now(cx: &mut App) {
    if matches!(
        cx.try_global::<UpdateState>(),
        Some(UpdateState::Checking | UpdateState::Downloading)
    ) {
        return;
    }
    set(UpdateState::Checking, cx);
    let task = cx.background_spawn(async { check() });
    cx.spawn(async move |cx| {
        let state = match task.await {
            Ok(Some(update)) => UpdateState::Available(update),
            Ok(None) => UpdateState::Current,
            Err(message) => UpdateState::Unavailable(message),
        };
        cx.update(|cx| set(state, cx));
    })
    .detach();
}

fn start_update(cx: &mut App) {
    let Some(UpdateState::Available(update)) = cx.try_global::<UpdateState>() else {
        return;
    };
    let update = update.clone();
    set(UpdateState::Downloading, cx);
    let task = cx.background_spawn(async move { update.download() });
    cx.spawn(async move |cx| {
        let download = task.await;
        cx.update(|cx| {
            let result = download.and_then(|download| {
                if !Workspace::ready_for_update(cx) {
                    return Err("update.busy");
                }
                download.launch().map_err(|_| "update.install_error")
            });
            match result {
                Ok(()) => Workspace::quit_all(cx),
                Err(message) => set(UpdateState::Failed(message), cx),
            }
        });
    })
    .detach();
}

fn install_button(id: &'static str, update: &Update) -> Button {
    let version = update.version.to_string();
    Button::new(id)
        .primary()
        .label(label("update.install").replace("{version}", &version))
        .tooltip(label("update.available").replace("{version}", &version))
        .on_click(|_, _, cx| start_update(cx))
}

pub(crate) fn has_update_action(cx: &App) -> bool {
    matches!(
        cx.try_global::<UpdateState>(),
        Some(UpdateState::Available(_) | UpdateState::Downloading)
    )
}

pub(crate) fn render_update_action(cx: &App) -> Option<AnyElement> {
    match cx.try_global::<UpdateState>()? {
        UpdateState::Available(update) => Some(
            install_button("install-update", update)
                .small()
                .compact()
                .occlude()
                .into_any_element(),
        ),
        UpdateState::Downloading => Some(
            LiveRegion::new("update-progress", label("update.updating"))
                .text_xs()
                .whitespace_nowrap()
                .into_any_element(),
        ),
        _ => None,
    }
}
pub(crate) fn render_about_updates(cx: &App) -> Div {
    let state = cx.try_global::<UpdateState>();
    let message = match state {
        Some(UpdateState::Available(update)) => {
            label("update.available").replace("{version}", &update.version.to_string())
        }
        Some(UpdateState::Checking) => label("update.checking"),
        Some(UpdateState::Current) => label("update.current"),
        Some(UpdateState::Downloading) => label("update.downloading"),
        Some(UpdateState::Unavailable(key) | UpdateState::Failed(key)) => label(key),
        None => String::new(),
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(LiveRegion::new("about-update-status", message).text_sm())
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("check-updates")
                        .label(label("update.check"))
                        .disabled(matches!(
                            state,
                            Some(UpdateState::Checking | UpdateState::Downloading)
                        ))
                        .on_click(|_, _, cx| check_now(cx)),
                )
                .when_some(state, |d, state| match state {
                    UpdateState::Available(update) => {
                        d.child(install_button("about-update", update))
                    }
                    _ => d,
                }),
        )
}

pub(crate) fn render_error(cx: &App) -> Option<Div> {
    let UpdateState::Failed(message) = cx.try_global::<UpdateState>()? else {
        return None;
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .bg(cx.theme().muted)
            .child(
                LiveRegion::new("update-error", label(message))
                    .min_w_0()
                    .flex_1()
                    .text_sm(),
            )
            .child(
                Button::new("retry-update")
                    .small()
                    .label(label("update.check"))
                    .on_click(|_, _, cx| check_now(cx)),
            )
            .child(
                Button::new("dismiss-update")
                    .small()
                    .ghost()
                    .label(label("update.dismiss"))
                    .on_click(|_, _, cx| set(UpdateState::Unavailable(message), cx)),
            ),
    )
}
