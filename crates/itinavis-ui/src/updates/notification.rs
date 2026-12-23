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
    Manual(Version),
    Failed {
        version: Option<Version>,
        has_github_release: bool,
        message: &'static str,
    },
}

impl Global for UpdateState {}

impl UpdateState {
    pub(super) fn github_version(&self) -> Option<&Version> {
        match self {
            Self::Manual(version)
            | Self::Failed {
                version: Some(version),
                has_github_release: true,
                ..
            } => Some(version),
            _ => None,
        }
    }
}

fn set(state: UpdateState, cx: &mut App) {
    cx.set_global(state);
    cx.refresh_windows();
}

pub(crate) fn check_at_startup(cx: &mut App) {
    if let Ok(version) = std::env::var(FAILURE) {
        set(
            UpdateState::Failed {
                version: newer(&version),
                has_github_release: false,
                message: "update.install_error",
            },
            cx,
        );
    } else {
        check_releases(true, cx);
    }
}

pub(crate) fn check_now(cx: &mut App) {
    check_releases(false, cx);
}

fn check_releases(at_startup: bool, cx: &mut App) {
    if matches!(
        cx.try_global::<UpdateState>(),
        Some(UpdateState::Checking | UpdateState::Downloading)
    ) {
        return;
    }
    set(UpdateState::Checking, cx);
    let task = cx.background_spawn(async move { check(at_startup) });
    cx.spawn(async move |cx| {
        let state = match task.await {
            Ok(Some(Offer::Automatic(update))) => UpdateState::Available(update),
            Ok(Some(Offer::Manual(version))) => UpdateState::Manual(version),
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
    let version = update.version.clone();
    let has_github_release = update.source == Source::GitHub || update.mirror;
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
                Err(message) => set(
                    UpdateState::Failed {
                        version: Some(version),
                        has_github_release,
                        message,
                    },
                    cx,
                ),
            }
        });
    })
    .detach();
}

fn update_button(id: &'static str, version: &Version) -> Button {
    Button::new(id)
        .primary()
        .label(label("update.install").replace("{version}", &version.to_string()))
}

fn install_button(id: &'static str, update: &Update) -> Button {
    update_button(id, &update.version)
        .tooltip(label("update.available").replace("{version}", &update.version.to_string()))
        .on_click(|_, _, cx| start_update(cx))
}

pub(crate) fn has_update_action(cx: &App) -> bool {
    matches!(
        cx.try_global::<UpdateState>(),
        Some(UpdateState::Available(_) | UpdateState::Manual(_) | UpdateState::Downloading)
    )
}

pub(crate) fn render_update_action(cx: &Context<Workspace>) -> Option<AnyElement> {
    match cx.try_global::<UpdateState>()? {
        UpdateState::Available(update) => Some(
            install_button("install-update", update)
                .small()
                .compact()
                .occlude()
                .into_any_element(),
        ),
        UpdateState::Manual(version) => Some(
            update_button("manual-update", version)
                .small()
                .compact()
                .occlude()
                .tooltip(manual_message(version))
                .on_click(
                    cx.listener(|w, _, win, cx| w.perform(crate::menus::Item::About, win, cx)),
                )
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

fn manual_message(version: &Version) -> String {
    label("update.manual").replace("{version}", &version.to_string())
}

fn failed_message(version: Option<&Version>, message: &'static str) -> String {
    match version {
        Some(version) => format!(
            "{}. {}",
            label("update.new_version").replace("{version}", &version.to_string()),
            label(message),
        ),
        None => label(message),
    }
}

fn release_button(id: &'static str, version: Option<&Version>) -> Button {
    let url = releases::release_url(version);
    Button::new(id)
        .label(label(if version.is_some() {
            "update.open_release"
        } else {
            "update.open_releases"
        }))
        .tooltip(url.clone())
        .on_click(move |_, _, cx| cx.open_url(&url))
}

pub(crate) fn render_about_updates(cx: &App) -> Div {
    // TODO: Add a public website link next to the repository once the site is ready.
    let state = cx.try_global::<UpdateState>();
    let message = match state {
        Some(UpdateState::Available(update)) => {
            label("update.available").replace("{version}", &update.version.to_string())
        }
        Some(UpdateState::Checking) => label("update.checking"),
        Some(UpdateState::Current) => label("update.current"),
        Some(UpdateState::Downloading) => label("update.downloading"),
        Some(UpdateState::Unavailable(key)) => label(key),
        Some(UpdateState::Manual(version)) => manual_message(version),
        Some(UpdateState::Failed {
            version, message, ..
        }) => failed_message(version.as_ref(), message),
        None => String::new(),
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .child(label("update.repository"))
                .child(
                    Button::new("update-repository")
                        .small()
                        .link()
                        .compact()
                        .label(format!("github.com/{REPOSITORY}"))
                        .tooltip(releases::repository_url())
                        .on_click(|_, _, cx| cx.open_url(&releases::repository_url())),
                ),
        )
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
                    // Replacing the app manually would erase the profile too.
                    UpdateState::Unavailable("update.profile_in_bundle") => d,
                    UpdateState::Manual(_)
                    | UpdateState::Failed { .. }
                    | UpdateState::Unavailable(_) => {
                        d.child(release_button("about-release", state.github_version()))
                    }
                    _ => d,
                }),
        )
}

pub(crate) fn render_error(cx: &App) -> Option<Div> {
    let state = cx.try_global::<UpdateState>()?;
    let UpdateState::Failed {
        version, message, ..
    } = state
    else {
        return None;
    };
    let github_version = state.github_version().cloned();
    let message = *message;
    Some(
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .bg(cx.theme().muted)
            .child(
                LiveRegion::new("update-error", failed_message(version.as_ref(), message))
                    .min_w_0()
                    .flex_1()
                    .text_sm(),
            )
            .child(release_button("error-release", github_version.as_ref()).small())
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
                    .on_click(move |_, _, cx| {
                        set(
                            match github_version.clone() {
                                Some(version) => UpdateState::Manual(version),
                                None => UpdateState::Unavailable(message),
                            },
                            cx,
                        )
                    }),
            ),
    )
}
