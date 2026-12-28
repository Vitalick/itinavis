//! No workspace, plugins, restore tasks or server connections until the
//! workspace has been unlocked. The prompt owns the one-shot continuation.
use crate::*;
use itinavis_config::Protection;
use zeroize::Zeroizing;

type Launch = Box<dyn FnOnce(Option<AnyWindowHandle>, &mut App)>;

pub(crate) fn after_unlock(
    cx: &mut App,
    launch: impl FnOnce(Option<AnyWindowHandle>, &mut App) + 'static,
) {
    let profile =
        settings::config_file("appearance").and_then(|path| Protection::for_settings(&path));
    let profile = match profile.and_then(|p| p.required().map(|locked| (p, locked))) {
        Ok((_, false)) => return launch(None, cx),
        Ok((p, true)) => Some(p),
        Err(_) => None,
    };
    gpui_kit::component::set_locale(Settings::default().language);
    let bounds = Bounds::centered(None, size(px(460.), px(285.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(370.), px(250.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Itinavis".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |win, cx| {
        cx.activate(true);
        cx.new(|cx| Unlock::new(profile, Box::new(launch), win, cx))
    })
    .detach_and_log_err(cx);
}

struct Unlock {
    profile: Option<Protection>,
    password: Entity<InputState>,
    launch: Option<Launch>,
    busy: bool,
    error: Option<&'static str>,
}

impl Unlock {
    fn new(
        profile: Option<Protection>,
        launch: Launch,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let password = cx.new(|cx| InputState::new(win, cx).masked(true));
        cx.subscribe_in(&password, win, |s, _, event, win, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.submit(win, cx);
            }
        })
        .detach();
        let field = password.clone();
        win.on_next_frame(move |win, cx| field.update(cx, |f, cx| f.focus(win, cx)));
        Self {
            error: profile.is_none().then_some("master.failed"),
            profile,
            password,
            launch: Some(launch),
            busy: false,
        }
    }

    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.profile.clone() else {
            return;
        };
        if self.busy || self.launch.is_none() {
            return;
        }
        let password = Zeroizing::new(self.password.read(cx).value().to_string());
        self.busy = true;
        self.error = None;
        cx.notify();
        let job = cx.background_spawn(async move { profile.unlock(&password) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |s, win, cx| {
                s.password
                    .update(cx, |field, cx| field.set_value("", win, cx));
                match result {
                    Ok(()) => {
                        if let Some(launch) = s.launch.take() {
                            launch(Some(win.window_handle()), cx);
                        }
                    }
                    Err(error) => {
                        s.error = Some(match error.kind() {
                            std::io::ErrorKind::PermissionDenied => "master.invalid",
                            std::io::ErrorKind::AlreadyExists => "master.changed",
                            _ => "master.failed",
                        });
                        s.busy = false;
                        let field = s.password.clone();
                        win.on_next_frame(move |win, cx| {
                            field.update(cx, |f, cx| f.focus(win, cx))
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Unlock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("unlock-workspace")
            .test_support()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .flex()
            .flex_col()
            .p_4()
            .gap_3()
            .text_sm()
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "escape" && !s.busy {
                    win.remove_window();
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label("master.title")),
            )
            .when(self.profile.is_some(), |d| {
                d.child(label("master.prompt")).child(
                    Input::new(&self.password)
                        .id("master-input")
                        .aria_label(label("master.password"))
                        .disabled(self.busy),
                )
            })
            .when_some(self.error, |d, error| {
                d.child(
                    div()
                        .id("master-error")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(label(error))
                        .text_color(cx.theme().danger)
                        .child(label(error)),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("master-cancel")
                            .label(label("common.cancel"))
                            .disabled(self.busy)
                            .on_click(|_, win, _| win.remove_window()),
                    )
                    .when(self.profile.is_some(), |d| {
                        d.child(
                            Button::new("master-unlock")
                                .primary()
                                .label(label(if self.busy {
                                    "master.working"
                                } else {
                                    "master.unlock"
                                }))
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, win, cx| s.submit(win, cx))),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Protection, after_unlock, settings};
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
    use std::{cell::Cell, rc::Rc};

    #[gpui_kit::test]
    async fn master_password_gates_startup_and_retries_without_loading_the_workspace(
        cx: &mut TestAppContext,
    ) {
        let launched = Rc::new(Cell::new(0));
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let count = launched.clone();
            after_unlock(cx, move |gate, _| {
                assert!(gate.is_none());
                count.set(count.get() + 1);
            });
        });
        assert_eq!(launched.get(), 1);
        let path = settings::config_file("appearance").unwrap();
        let profile = Protection::for_settings(&path).unwrap();
        profile.change_password("", Some("test secret")).unwrap();
        let start = |cx: &mut TestAppContext| {
            let count = launched.clone();
            cx.update(|cx| {
                after_unlock(cx, move |gate, _| {
                    assert!(gate.is_some());
                    count.set(count.get() + 1);
                })
            });
            cx.run_until_parked();
            cx.update(|cx| cx.windows()[0])
        };
        let gate = start(cx);
        cx.update_window(gate, |_, win, cx| {
            win.render_frame(cx);
            win.click("master-cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(launched.get(), 1);
        let gate = start(cx);
        cx.update_window(gate, |_, win, cx| {
            win.render_frame(cx);
            win.click("master-input", cx);
            win.input("wrong password", cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(launched.get(), 1);
        cx.update_window(gate, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("master-error").visible());
            win.click("master-input", cx);
            win.input("test secret", cx);
            win.click("master-unlock", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(launched.get(), 2);
        profile.change_password("test secret", None).unwrap();
        cx.update(|cx| {
            let count = launched.clone();
            after_unlock(cx, move |gate, _| {
                assert!(gate.is_none());
                count.set(count.get() + 1);
            });
        });
        assert_eq!(launched.get(), 3);
    }
}
