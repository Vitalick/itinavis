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
            Self::Interface => "pref_port_interface",
            Self::Startup => "startup_open",
            Self::Panes => "pref_panes",
            Self::Viewers => "pref_viewers",
            Self::Transfers => "pref_transfer",
            Self::Terminal => "pref_terminal",
            Self::Plugins => "pref_port_plugins",
            Self::Servers => "pref_port_servers",
            Self::Keys => "pref_port_keys",
        }
    }
}

struct Chooser {
    backup: Option<Backup>,
    available: BTreeSet<Part>,
    selected: BTreeSet<Part>,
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
                            .label(label("pref_port_all"))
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
        let hint = if self.selected.is_empty() {
            "pref_port_empty"
        } else if self.backup.is_some() {
            "pref_port_merge"
        } else {
            "pref_port_privacy"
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
                    .child(label("pref_port_password")),
            )
        })
    }
}

impl Preferences {
    pub(super) fn choose_parts(
        &self,
        backup: Option<Backup>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let importing = backup.is_some();
        let available: BTreeSet<_> = Part::ALL
            .into_iter()
            .filter(|&part| match &backup {
                Some(data) => data.contains(part),
                None => match part {
                    Part::Keys => remote::KeyBackup::available(),
                    Part::Plugins => self.plugins.ready(),
                    _ => true,
                },
            })
            .collect();
        // Including encrypted key material always requires an explicit selection.
        let mut selected = available.clone();
        if !self.plugins.ready() {
            selected.remove(&Part::Plugins);
        }
        selected.remove(&Part::Keys);
        let form = cx.new(|_| Chooser {
            backup,
            available,
            selected,
        });
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, win, _| {
            let form = form.clone();
            let owner = owner.clone();
            d.confirm()
                .title(label(if importing {
                    "pref_port_import"
                } else {
                    "pref_port_export"
                }))
                .width((win.viewport_size().width - px(32.)).min(px(520.)))
                .footer(commands::buttons(if importing {
                    "pref_port_load"
                } else {
                    "pref_port_save"
                }))
                .child(form.clone())
                .on_ok(move |_, win, cx| {
                    if form.read(cx).selected.is_empty() {
                        return false;
                    }
                    let (data, parts) =
                        form.update(cx, |s, _| (s.backup.take(), s.selected.clone()));
                    let _ = owner.update(cx, |s, cx| {
                        if let Some(data) = data {
                            let result = s.stage_backup(data, &parts, win, cx);
                            s.finish_file(result, cx);
                        } else if !importing {
                            s.export_file(&parts, win, cx);
                        }
                    });
                    true
                })
        });
    }
}
