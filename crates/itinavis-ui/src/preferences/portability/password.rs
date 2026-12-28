use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::dialog::DialogId;
use std::{path::PathBuf, sync::Arc};

pub(super) type Password = Zeroizing<String>;

pub(super) struct NewPassword {
    password: Entity<InputState>,
    repeat: Entity<InputState>,
    error: Option<&'static str>,
}

fn masked(win: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(win, cx).masked(true))
}

fn field(id: &'static str, input: &Entity<InputState>, busy: bool) -> Div {
    div().flex().flex_col().gap_1().child(label(id)).child(
        Input::new(input)
            .id(id)
            .aria_label(label(id))
            .disabled(busy),
    )
}

impl NewPassword {
    pub(super) fn new(win: &mut Window, cx: &mut App) -> Self {
        Self {
            password: masked(win, cx),
            repeat: masked(win, cx),
            error: None,
        }
    }

    pub(super) fn focus(&self, win: &mut Window) {
        let input = self.password.clone();
        win.on_next_frame(move |win, cx| input.update(cx, |f, cx| f.focus(win, cx)));
    }

    pub(super) fn controls(&self, busy: bool, cx: &App) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(field("settings.backup.password.new", &self.password, busy))
            .child(field("settings.backup.password.repeat", &self.repeat, busy))
            .when_some(self.error, |d, error| {
                d.child(div().text_color(cx.theme().danger).child(label(error)))
            })
    }

    pub(super) fn validate(&mut self, cx: &App) -> Option<Password> {
        let value = self.password.read(cx).value();
        self.error = if value.chars().count() < 8 {
            Some("settings.backup.password.short")
        } else if value != self.repeat.read(cx).value() {
            Some("settings.backup.password.mismatch")
        } else {
            None
        };
        self.error
            .is_none()
            .then(|| Password::new(value.to_string()))
    }
}

#[derive(Clone)]
enum Target {
    File(Arc<SettingsFile>),
    Workspace(itinavis_config::Protection),
}

pub(super) struct PasswordDialog {
    dialog: Option<DialogId>,
    path: PathBuf,
    target: Target,
    importer: Option<WeakEntity<Preferences>>,
    current: Option<Entity<InputState>>,
    next: Option<NewPassword>,
    remove_password: bool,
    busy: bool,
    error: Option<&'static str>,
}

impl PasswordDialog {
    pub(super) fn open(
        path: PathBuf,
        file: SettingsFile,
        importer: Option<WeakEntity<Preferences>>,
        win: &mut Window,
        cx: &mut App,
    ) {
        let protected = file.protected;
        Self::show(
            path,
            Target::File(Arc::new(file)),
            protected,
            importer,
            win,
            cx,
        )
    }

    pub(super) fn workspace(win: &mut Window, cx: &mut App) -> io::Result<()> {
        let path = settings::config_file("appearance")?;
        let protection = itinavis_config::Protection::for_settings(&path)?;
        let protected = protection.required()?;
        Self::show(
            path.parent().unwrap().to_owned(),
            Target::Workspace(protection),
            protected,
            None,
            win,
            cx,
        );
        Ok(())
    }

    fn show(
        path: PathBuf,
        target: Target,
        protected: bool,
        importer: Option<WeakEntity<Preferences>>,
        win: &mut Window,
        cx: &mut App,
    ) {
        let importing = importer.is_some();
        let master = matches!(target, Target::Workspace(_));
        let form = cx.new(|cx| Self {
            dialog: None,
            path,
            current: protected.then(|| masked(win, cx)),
            next: (!importing).then(|| NewPassword::new(win, cx)),
            target,
            importer,
            remove_password: false,
            busy: false,
            error: None,
        });
        let body = form.clone();
        let id = win.open_alert_dialog(cx, move |dialog, win, cx| {
            let busy = body.read(cx).busy;
            let submit = body.clone();
            let d = dialog
                .confirm()
                .width((win.viewport_size().width - px(32.)).min(px(480.)))
                .title(label(if master {
                    "master.title"
                } else if importing {
                    "settings.backup.password.unlock"
                } else {
                    "settings.backup.password.title"
                }))
                .child(body.clone())
                .on_cancel(move |_, _, _| !busy)
                .on_ok(move |_, win, cx| {
                    submit.update(cx, |s, cx| s.submit(win, cx));
                    false
                });
            if busy {
                d.footer(label(if master {
                    "master.working"
                } else {
                    "settings.backup.password.working"
                }))
            } else {
                d.footer(commands::buttons(if importing {
                    "common.open"
                } else {
                    "settings.backup.password.save"
                }))
            }
        });
        form.update(cx, |s, _| {
            s.dialog = Some(id);
            if let Some(input) = s.current.clone() {
                win.on_next_frame(move |win, cx| input.update(cx, |f, cx| f.focus(win, cx)));
            } else if let Some(fields) = &s.next {
                fields.focus(win);
            }
        });
    }

    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = None;
        cx.notify();
        let current = self
            .current
            .as_ref()
            .map(|field| Password::new(field.read(cx).value().to_string()))
            .unwrap_or_default();
        let mut next = None;
        if let Some(fields) = &mut self.next
            && !self.remove_password
        {
            let Some(password) = fields.validate(cx) else {
                return;
            };
            next = Some(password);
        }
        self.busy = true;
        let target = self.target.clone();
        let path = self.path.clone();
        let importing = self.importer.is_some();
        let job = cx.background_spawn(async move {
            let next = next.as_ref().map(|p| p.as_str());
            match target {
                Target::File(file) if importing => file.open(&current).map(Some),
                Target::File(file) => file.change_password(&path, &current, next).map(|_| None),
                Target::Workspace(profile) => profile.change_password(&current, next).map(|_| None),
            }
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |s, win, cx| {
                s.busy = false;
                let master = matches!(s.target, Target::Workspace(_));
                let backup = match result {
                    Ok(backup) => backup,
                    Err(error) => {
                        s.error = Some(match error.kind() {
                            io::ErrorKind::PermissionDenied if master => "master.invalid",
                            io::ErrorKind::AlreadyExists if master => "master.changed",
                            _ if master => "master.failed",
                            io::ErrorKind::AlreadyExists => "settings.backup.password.changed",
                            io::ErrorKind::InvalidInput if s.current.is_some() => {
                                "settings.backup.password.invalid"
                            }
                            _ => "settings.backup.password.failed",
                        });
                        cx.notify();
                        return;
                    }
                };
                if let Some(id) = s.dialog {
                    win.close_dialog_by_id(id, cx);
                }
                if let Some(importer) = &s.importer {
                    let _ = importer.update(cx, |form, cx| form.choose_parts(backup, win, cx));
                } else {
                    win.push_notification(
                        Notification::success(label(if master {
                            if s.remove_password {
                                "master.removed"
                            } else {
                                "master.saved"
                            }
                        } else if s.remove_password {
                            "settings.backup.password.removed"
                        } else {
                            "settings.backup.password.saved"
                        })),
                        cx,
                    );
                }
            });
        })
        .detach();
    }
}

impl Render for PasswordDialog {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .max_h(win.viewport_size().height * 0.62)
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .when(matches!(self.target, Target::File(_)), |d| {
                d.child(div().truncate().child(self.path.display().to_string()))
            });
        if let Some(current) = &self.current {
            body = body.child(field(
                "settings.backup.password.current",
                current,
                self.busy,
            ));
        }
        if let Some(next) = &self.next {
            let master = matches!(self.target, Target::Workspace(_));
            if self.current.is_some() {
                body = body.child(
                    Checkbox::new("remove-settings-password")
                        .label(label(if master {
                            "master.remove"
                        } else {
                            "settings.backup.password.remove"
                        }))
                        .checked(self.remove_password)
                        .disabled(self.busy)
                        .on_change(cx.listener(|s, checked, _, cx| {
                            s.remove_password = *checked;
                            s.error = None;
                            cx.notify();
                        })),
                );
            }
            if !self.remove_password {
                body = body.child(next.controls(self.busy, cx));
            }
            body = body.child(div().text_color(cx.theme().muted_foreground).child(label(
                if master {
                    if self.remove_password {
                        "master.warning"
                    } else {
                        "master.hint"
                    }
                } else if self.remove_password {
                    "settings.backup.password.warning"
                } else {
                    "settings.backup.password.hint"
                },
            )));
        }
        body.when_some(self.error, |d, error| {
            d.child(div().text_color(cx.theme().danger).child(label(error)))
        })
    }
}
