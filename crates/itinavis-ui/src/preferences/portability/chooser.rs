use super::*;
use crate::controls::Checkbox;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Interface,
    Startup,
    Panes,
    Viewers,
    Transfers,
    Terminal,
    Plugins,
    Servers,
    Keys,
}

impl Part {
    pub(super) const ALL: [Self; 9] = [
        Self::Interface,
        Self::Startup,
        Self::Panes,
        Self::Viewers,
        Self::Transfers,
        Self::Terminal,
        Self::Plugins,
        Self::Servers,
        Self::Keys,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Interface => "settings.backup.sections.interface",
            Self::Startup => "startup.open",
            Self::Panes => "settings.sections.panes",
            Self::Viewers => "settings.sections.viewers",
            Self::Transfers => "settings.sections.transfer",
            Self::Terminal => "settings.sections.terminal",
            Self::Plugins => "settings.backup.sections.plugins",
            Self::Servers => "settings.backup.sections.servers",
            Self::Keys => "settings.backup.sections.keys",
        }
    }
}

pub(super) struct Chooser {
    backup: Option<Backup>,
    available: BTreeSet<Part>,
    selected: BTreeSet<Part>,
    password: Option<NewPassword>,
}

impl Render for Chooser {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.available.len() == self.selected.len();
        let mut list = div()
            .max_h(win.viewport_size().height * 0.62)
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .pb_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Checkbox::new("portable-all")
                            .label(label("settings.backup.sections.all"))
                            .checked(all)
                            .mixed(!all && !self.selected.is_empty())
                            .on_change(cx.listener(|s, checked, _, cx| {
                                if *checked {
                                    s.selected.clone_from(&s.available);
                                } else {
                                    s.selected.clear();
                                }
                                cx.notify();
                            })),
                    ),
            );
        for &part in &self.available {
            let count = self.backup.as_ref().and_then(|b| match part {
                Part::Servers => b.servers.as_ref().map(remote::ServerBackup::len),
                Part::Keys => b.keys.as_ref().map(remote::KeyBackup::len),
                _ => None,
            });
            let mut title = label(part.title());
            if let Some(n) = count {
                title.push_str(&format!(" ({n})"));
            }
            list = list.child(
                Checkbox::new(part.title())
                    .label(title)
                    .checked(self.selected.contains(&part))
                    .on_change(cx.listener(move |s, checked, _, cx| {
                        if *checked {
                            s.selected.insert(part);
                        } else {
                            s.selected.remove(&part);
                        }
                        cx.notify();
                    })),
            );
        }
        if self.backup.is_none() {
            list = list.child(
                Checkbox::new("protect-settings")
                    .label(label("settings.backup.password.protect"))
                    .checked(self.password.is_some())
                    .on_change(cx.listener(|form, checked: &bool, win, cx| {
                        form.password = checked.then(|| {
                            let fields = NewPassword::new(win, cx);
                            fields.focus(win);
                            fields
                        });
                        cx.notify();
                    })),
            );
            if let Some(fields) = &self.password {
                list = list.child(fields.controls(false, cx));
            }
        }
        let hint = if self.selected.is_empty() {
            "settings.backup.sections.empty"
        } else if self.backup.is_some() {
            "settings.backup.sections.merge"
        } else if self.password.is_some() {
            "settings.backup.password.hint"
        } else {
            "settings.backup.sections.privacy"
        };
        list.child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .text_color(if self.selected.is_empty() {
                    cx.theme().danger
                } else {
                    cx.theme().muted_foreground
                })
                .child(label(hint)),
        )
        .when(self.available.contains(&Part::Keys), |list| {
            list.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("settings.backup.sections.password")),
            )
        })
    }
}

impl Chooser {
    pub(super) fn open(
        backup: Option<Backup>,
        plugins_ready: bool,
        win: &mut Window,
        cx: &mut App,
        submit: impl Fn(Option<Backup>, &BTreeSet<Part>, Option<Password>, &mut Window, &mut App)
        + 'static,
    ) {
        let importing = backup.is_some();
        let available: BTreeSet<_> = Part::ALL
            .into_iter()
            .filter(|&part| match &backup {
                Some(data) => data.contains(part),
                None => match part {
                    Part::Keys => remote::KeyBackup::available(),
                    Part::Plugins => plugins_ready,
                    _ => true,
                },
            })
            .collect();
        // Including encrypted key material always requires an explicit selection.
        let mut selected = available.clone();
        if !plugins_ready {
            selected.remove(&Part::Plugins);
        }
        selected.remove(&Part::Keys);
        let form = cx.new(|_| Chooser {
            backup,
            available,
            selected,
            password: None,
        });
        let submit = std::rc::Rc::new(submit);
        win.open_alert_dialog(cx, move |d, win, _| {
            let form = form.clone();
            let submit = submit.clone();
            d.confirm()
                .title(label(if importing {
                    "settings.backup.sections.import"
                } else {
                    "settings.backup.sections.export"
                }))
                .width((win.viewport_size().width - px(32.)).min(px(520.)))
                .footer(commands::buttons(if importing {
                    "settings.backup.sections.load"
                } else {
                    "settings.backup.sections.save"
                }))
                .child(form.clone())
                .on_ok(move |_, win, cx| {
                    if form.read(cx).selected.is_empty() {
                        return false;
                    }
                    let Some((data, parts, password)) = form.update(cx, |s, cx| {
                        let password = match &mut s.password {
                            Some(fields) => {
                                cx.notify();
                                Some(fields.validate(cx)?)
                            }
                            None => None,
                        };
                        Some((s.backup.take(), s.selected.clone(), password))
                    }) else {
                        return false;
                    };
                    submit(data, &parts, password, win, cx);
                    true
                })
        });
    }
}
