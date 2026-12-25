use super::*;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable, WindowExt, button::ButtonVariants, input::TextareaState,
        live_region::LiveRegion,
    },
    prelude::FluentBuilder,
    *,
};
use itinavis::label;
use itinavis_ui_components::Button;
use itinavis_ui_components::Textarea;
use std::sync::Arc;

#[cfg(test)]
mod tests;

const CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Default)]
pub(super) struct Checks {
    website: Option<CheckPhase>,
    github: Option<CheckPhase>,
}

impl Checks {
    fn record(&mut self, source: Source, phase: CheckPhase) {
        match source {
            Source::Website => self.website = Some(phase),
            Source::GitHub => self.github = Some(phase),
        }
    }

    fn message(&self) -> String {
        let mut lines = Vec::new();
        for (source, phase) in [
            (Source::GitHub, self.github),
            (Source::Website, self.website),
        ] {
            if let Some(phase) = phase {
                let key = match phase {
                    CheckPhase::Releases => "update.checking",
                    CheckPhase::IndexSignature => "update.index_signature",
                    CheckPhase::Metadata => "update.metadata",
                    CheckPhase::MetadataSignature => "update.metadata_signature",
                    CheckPhase::PackageSignature => "update.package_signature",
                    CheckPhase::Availability => "update.availability",
                    CheckPhase::Available => "update.found",
                    CheckPhase::Current => "update.current",
                    CheckPhase::Manual => "update.manual_only",
                    CheckPhase::Failed => "update.source_failed",
                };
                lines.push(format!("{} · {}", source.name(), label(key)));
            }
        }
        if lines.is_empty() {
            label("update.checking")
        } else {
            lines.join("\n")
        }
    }
}

impl Source {
    fn name(self) -> String {
        match self {
            Self::Website => label("update.alternate_source"),
            Self::GitHub => "GitHub".into(),
        }
    }
}

impl DownloadPhase {
    fn message(self) -> String {
        match self {
            Self::Fetching(source) => {
                format!("{} · {}", source.name(), label("update.downloading"))
            }
            Self::Verifying => label("update.package_signature"),
        }
    }
}

// All windows, including an open About dialog, share a single download.
pub(super) enum UpdateState {
    Checking(Checks),
    Current,
    Installed,
    Unavailable(&'static str),
    Available(Arc<Update>),
    Downloading(DownloadPhase),
    Manual(Version, ReleaseNotes),
    Failed {
        version: Option<Version>,
        has_github_release: bool,
        message: &'static str,
    },
}

impl Global for UpdateState {}

impl UpdateState {
    fn busy(&self) -> bool {
        matches!(self, Self::Checking(_) | Self::Downloading(_))
    }

    pub(super) fn github_version(&self) -> Option<&Version> {
        match self {
            Self::Manual(version, _)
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

fn restart_result(expected: Version) -> UpdateState {
    if expected.to_string() == env!("CARGO_PKG_VERSION") {
        UpdateState::Installed
    } else {
        UpdateState::Failed {
            version: None,
            has_github_release: false,
            message: "update.install_error",
        }
    }
}

pub(super) fn scheduled_check(cx: &mut App) {
    match cx.try_global::<UpdateState>() {
        // A confirmation dialog holds its own reference to the offered version.
        Some(UpdateState::Available(offer)) if Arc::strong_count(offer) > 1 => return,
        Some(UpdateState::Installed | UpdateState::Failed { .. }) => return,
        _ => {}
    }
    check_releases(true, cx);
}

pub(crate) fn check_at_startup(expected: Option<Version>, cx: &mut App) {
    // The application starts one timer, independent of the number of windows.
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(CHECK_INTERVAL).await;
            cx.update(scheduled_check);
        }
    })
    .detach();
    if let Ok(version) = std::env::var(FAILURE) {
        set(
            UpdateState::Failed {
                version: newer(&version),
                has_github_release: false,
                message: "update.install_error",
            },
            cx,
        );
    } else if let Some(version) = expected {
        set(restart_result(version), cx);
    } else {
        check_releases(true, cx);
    }
}

pub(crate) fn check_now(cx: &mut App) {
    check_releases(false, cx);
}

// Drain each operation's own events before publishing its final result.
// Both sources can report from worker threads without touching the UI.
fn run_with_progress<P: Send + 'static, T: Send + 'static>(
    cx: &mut App,
    work: impl FnOnce(&(dyn Fn(P) + Sync)) -> T + Send + 'static,
    progress: impl Fn(P, &mut App) + 'static,
    finish: impl FnOnce(T, &mut App) + 'static,
) {
    let (tx, rx) = async_channel::unbounded();
    let task = cx.background_spawn(async move {
        work(&|event| {
            let _ = tx.try_send(event);
        })
    });
    cx.spawn(async move |cx| {
        while let Ok(event) = rx.recv().await {
            cx.update(|cx| progress(event, cx));
        }
        let result = task.await;
        cx.update(|cx| finish(result, cx));
    })
    .detach();
}

fn check_releases(automatic: bool, cx: &mut App) {
    if cx
        .try_global::<UpdateState>()
        .is_some_and(UpdateState::busy)
    {
        return;
    }
    set(UpdateState::Checking(Checks::default()), cx);
    run_with_progress(
        cx,
        move |report| check(automatic, |source, phase| report((source, phase))),
        |(source, phase), cx| {
            if let UpdateState::Checking(checks) = cx.global_mut::<UpdateState>() {
                checks.record(source, phase);
                cx.refresh_windows();
            }
        },
        |result, cx| {
            let state = match result {
                Ok(Some(Offer::Automatic(update))) => UpdateState::Available(Arc::new(update)),
                Ok(Some(Offer::Manual(version, notes))) => UpdateState::Manual(version, notes),
                Ok(None) => UpdateState::Current,
                Err(message) => UpdateState::Unavailable(message),
            };
            set(state, cx);
        },
    );
}

fn confirm_update(win: &mut Window, cx: &mut App) {
    let Some(UpdateState::Available(update)) = cx.try_global::<UpdateState>() else {
        return;
    };
    let update = update.clone();
    let text = update.notes.text(&gpui_kit::component::locale());
    let body = (!text.trim().is_empty()).then(|| {
        cx.new(|cx| {
            TextareaState::new(win, cx)
                .rows(9)
                .default_value(text.to_owned())
        })
    });
    win.open_alert_dialog(cx, move |dialog, win, _| {
        let update = update.clone();
        let title = label("update.confirm").replace("{version}", &update.version.to_string());
        let notes = match &body {
            Some(body) => notes_field(
                "confirm-update-notes",
                &update.version,
                body,
                (win.viewport_size().height * 0.35).min(win.rem_size() * 15.),
            ),
            None => div().text_sm().child(label("update.no_notes")),
        };
        dialog
            .confirm()
            .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 40.))
            .title(title)
            .child(notes)
            .child(div().mt_3().text_sm().child(label("update.restart")))
            .footer(crate::commands::buttons("update.proceed"))
            .on_ok(move |_, _, cx| {
                start_update(&update, cx);
                true
            })
    });
}

fn start_update(confirmed: &Arc<Update>, cx: &mut App) {
    // A check in another window may have replaced the offer while the dialog was open.
    let Some(UpdateState::Available(current)) = cx.try_global::<UpdateState>() else {
        return;
    };
    if !Arc::ptr_eq(confirmed, current) {
        return;
    }
    let update = confirmed.clone();
    let version = update.version.clone();
    let has_github_release = update.source == Source::GitHub || update.mirror;
    set(
        UpdateState::Downloading(DownloadPhase::Fetching(update.source)),
        cx,
    );
    run_with_progress(
        cx,
        move |report| update.download(report),
        |phase, cx| set(UpdateState::Downloading(phase), cx),
        move |download, cx| {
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
        },
    );
}

fn update_button(id: &'static str, version: &Version) -> Button {
    Button::new(id)
        .primary()
        .label(label("update.install").replace("{version}", &version.to_string()))
}

fn install_button(id: &'static str, update: &Update) -> Button {
    update_button(id, &update.version)
        .tooltip(update_tooltip(
            label("update.available").replace("{version}", &update.version.to_string()),
            &update.notes,
        ))
        .on_click(|_, win, cx| confirm_update(win, cx))
}

fn update_tooltip(message: String, notes: &ReleaseNotes) -> String {
    let text = notes.text(&gpui_kit::component::locale()).trim();
    if text.is_empty() {
        return message;
    }
    let text = if text.starts_with("Itinavis v") || text.starts_with("Changes since v") {
        text.find("\n- ").map_or(text, |start| &text[start + 1..])
    } else {
        text
    };
    let preview: String = text
        .lines()
        .take(4)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(180)
        .collect();
    let more = if preview.len() < text.len() {
        "…"
    } else {
        ""
    };
    format!("{message}\n\n{preview}{more}")
}

pub(crate) fn has_update_action(cx: &App) -> bool {
    matches!(
        cx.try_global::<UpdateState>(),
        Some(UpdateState::Available(_) | UpdateState::Manual(..) | UpdateState::Downloading(_))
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
        UpdateState::Manual(version, notes) => Some(
            update_button("manual-update", version)
                .small()
                .compact()
                .occlude()
                .tooltip(update_tooltip(manual_message(version), notes))
                .on_click(
                    cx.listener(|w, _, win, cx| w.perform(crate::menus::Item::About, win, cx)),
                )
                .into_any_element(),
        ),
        UpdateState::Downloading(phase) => Some(
            LiveRegion::new("update-progress", phase.message())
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

fn release_notes(win: &mut Window, cx: &mut App) -> Option<Div> {
    let (version, notes) = match cx.try_global::<UpdateState>()? {
        UpdateState::Available(update) => (&update.version, &update.notes),
        UpdateState::Manual(version, notes) => (version, notes),
        _ => return None,
    };
    let locale = gpui_kit::component::locale();
    let text = notes.text(&locale);
    if text.trim().is_empty() {
        return None;
    }
    let version = version.clone();
    let key = format!(
        "release-notes-{version}-{}-{}",
        &*locale,
        matches!(notes, ReleaseNotes::GitHub(_))
    );
    let height = (win.viewport_size().height * 0.25).min(win.rem_size() * 11.);
    let text = text.to_owned();
    let body = win.use_keyed_state(key, cx, move |win, cx| {
        TextareaState::new(win, cx).rows(6).default_value(text)
    });
    Some(notes_field("update-notes", &version, &body, height))
}

fn notes_field(
    id: &'static str,
    version: &Version,
    body: &Entity<TextareaState>,
    height: Pixels,
) -> Div {
    let title = label("update.notes").replace("{version}", &version.to_string());
    div().child(
        div()
            .id(id)
            .test_support()
            .flex()
            .flex_col()
            .gap_1()
            .text_sm()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .child(
                Textarea::new(body)
                    .aria_label(title)
                    .readonly(true)
                    .h(height),
            ),
    )
}

fn installed_message() -> String {
    label("update.installed").replace("{version}", env!("CARGO_PKG_VERSION"))
}

pub(crate) fn render_about_updates(win: &mut Window, cx: &mut App) -> Div {
    // TODO: Add a public website link next to the repository once the site is ready.
    let notes = release_notes(win, cx);
    let state = cx.try_global::<UpdateState>();
    let message = match state {
        Some(UpdateState::Available(update)) => {
            label("update.available").replace("{version}", &update.version.to_string())
        }
        Some(UpdateState::Checking(checks)) => checks.message(),
        Some(UpdateState::Current) => label("update.current"),
        Some(UpdateState::Installed) => installed_message(),
        Some(UpdateState::Downloading(phase)) => phase.message(),
        Some(UpdateState::Unavailable(key)) => label(key),
        Some(UpdateState::Manual(version, _)) => manual_message(version),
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
        .children(notes)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("check-updates")
                        .label(label("update.check"))
                        .disabled(state.is_some_and(UpdateState::busy))
                        .on_click(|_, _, cx| check_now(cx)),
                )
                .when_some(state, |d, state| match state {
                    UpdateState::Available(update) => {
                        d.child(install_button("about-update", update))
                    }
                    // Replacing the app manually would erase the profile too.
                    UpdateState::Unavailable("update.profile_in_bundle") => d,
                    UpdateState::Manual(..)
                    | UpdateState::Failed { .. }
                    | UpdateState::Unavailable(_) => {
                        d.child(release_button("about-release", state.github_version()))
                    }
                    _ => d,
                }),
        )
}

pub(crate) fn render_update_result(cx: &App) -> Option<Div> {
    let state = cx.try_global::<UpdateState>()?;
    if matches!(state, UpdateState::Installed) {
        return Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .bg(cx.theme().muted)
                .child(
                    LiveRegion::new("update-installed", installed_message())
                        .min_w_0()
                        .flex_1()
                        .text_sm(),
                )
                .child(
                    Button::new("dismiss-installed")
                        .small()
                        .ghost()
                        .label(label("update.dismiss"))
                        .on_click(|_, _, cx| check_releases(true, cx)),
                ),
        );
    }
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
                                Some(version) => UpdateState::Manual(
                                    version,
                                    ReleaseNotes::GitHub(String::new()),
                                ),
                                None => UpdateState::Unavailable(message),
                            },
                            cx,
                        )
                    }),
            ),
    )
}
