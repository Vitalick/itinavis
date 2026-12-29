use super::*;
use gpui_kit::component::{notification::Notification, scroll::ScrollableElement};

impl Shell {
    pub(in crate::terminal) fn ssh_log_controls(&self, cx: &Context<Self>) -> Option<Div> {
        if !self.closed {
            let missed = self.ssh_log.latest.as_ref()?.missed;
            return (missed != 0).then(|| {
                div().child(div().id("ssh-waiting").test_support().text_sm().child(
                    label("terminal.ssh_log.waiting").replace("{missed}", &missed.to_string()),
                ))
            });
        }
        let log = self.ssh_log.incident.as_ref()?;
        let mut panel = div().flex().flex_col().gap_1().text_sm();
        let mut buttons = div().flex().flex_wrap().gap_1().child(
            Button::new("ssh-details")
                .small()
                .ghost()
                .label(label(if self.ssh_log.expanded {
                    "terminal.ssh_log.hide"
                } else {
                    "terminal.ssh_log.details"
                }))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.ssh_log.expanded = !s.ssh_log.expanded;
                    cx.notify();
                })),
        );
        if log.unexpected() {
            panel = panel.child(label("terminal.ssh_log.window"));
            buttons = buttons
                .child(
                    Button::new("open-ssh-log")
                        .small()
                        .label(label("terminal.ssh_log.open"))
                        .on_click(cx.listener(|s, _, win, cx| {
                            if let Some(log) = &s.ssh_log.incident {
                                open_report(std::slice::from_ref(log), win, cx);
                            }
                        })),
                )
                .child(
                    Button::new("download-ssh-log")
                        .small()
                        .label(label("terminal.ssh_log.download"))
                        .on_click(cx.listener(|s, _, win, cx| {
                            if let Some(log) = &s.ssh_log.incident {
                                let text = open_report(std::slice::from_ref(log), win, cx);
                                win.on_next_frame(move |win, cx| save_report(text, win, cx));
                            }
                        })),
                );
        }
        if self.ssh_log.failed {
            panel = panel.child(label("terminal.ssh_log.write_error"));
        }
        if self.ssh_log.expanded {
            let mut rows = div()
                .id("ssh-details-events")
                .test_support()
                .max_h(rems(8.))
                .overflow_y_scroll();
            for (at, text) in log.events().into_iter().rev() {
                rows = rows.child(div().child(format!("{}  {text}", time(at))));
            }
            panel = panel.child(rows);
        }
        Some(panel.child(buttons))
    }
}

pub(crate) fn recent_disconnects() -> impl Fn(&App) -> Option<Div> {
    let snapshot = directory().and_then(|dir| recent(&dir)).map(Arc::new);
    move |cx| match &snapshot {
        Ok(logs) if logs.is_empty() => None,
        Ok(logs) => Some(render_recent(logs.clone(), cx)),
        Err(_) => Some(div().child(label("terminal.ssh_log.read_error"))),
    }
}

fn render_recent(logs: Arc<Vec<Incident>>, cx: &App) -> Div {
    let mut list = div()
        .flex()
        .flex_col()
        .gap_1()
        .max_h(rems(9.))
        .overflow_y_scrollbar();
    for (i, log) in logs.iter().enumerate() {
        let selected = logs.clone();
        list = list.child(
            Button::new(("ssh-disconnect", i))
                .small()
                .ghost()
                .label(log.heading())
                .on_click(move |_, win, cx| {
                    open_report(std::slice::from_ref(&selected[i]), win, cx);
                }),
        );
    }
    let mut section = div()
        .flex()
        .flex_col()
        .gap_1()
        .border_t_1()
        .border_color(cx.theme().border)
        .pt_2()
        .child(label("terminal.ssh_log.recent"))
        .child(list);
    if logs.len() > 1 {
        section = section.child(
            Button::new("compare-ssh-logs")
                .small()
                .label(label("terminal.ssh_log.compare"))
                .on_click(move |_, win, cx| {
                    open_report(&logs, win, cx);
                }),
        );
    }
    section
}

fn open_report(logs: &[Incident], win: &mut Window, cx: &mut App) -> Arc<String> {
    let export = Arc::new(report(logs));
    let preview = export.clone();
    let path = directory()
        .ok()
        .map(|dir| dir.join(file_name(logs[0].number)));
    let heading = logs[0].heading();
    let single = logs.len() == 1;
    win.open_dialog(cx, move |dialog, win, cx| {
        let text = preview.clone();
        let mut body = div()
            .text_sm()
            .max_h(win.viewport_size().height * 0.48)
            .overflow_y_scrollbar();
        for line in text.lines() {
            let highlight = line.contains('▶');
            body = body.child(
                div()
                    .when(highlight, |d| {
                        d.bg(cx.theme().muted).font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(line.to_owned()),
            );
        }
        let mut actions = div().flex().flex_wrap().gap_2();
        if single && let Some(file) = path.clone() {
            actions = actions.child(
                Button::new("ssh-log-folder")
                    .label(label("terminal.ssh_log.folder"))
                    .on_click(move |_, win, cx| {
                        if file.is_file() {
                            cx.reveal_path(&file);
                        } else {
                            win.push_notification(
                                Notification::error(label("terminal.ssh_log.read_error")),
                                cx,
                            );
                        }
                    }),
            );
        }
        dialog
            .title(label("terminal.ssh_log.preview"))
            .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 54.))
            .when(single, |d| {
                d.child(
                    div()
                        .id("ssh-log-highlight")
                        .test_support()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(heading.clone()),
                )
            })
            .child(body)
            .child(
                actions.child(
                    Button::new("save-ssh-report")
                        .primary()
                        .label(label("terminal.ssh_log.save"))
                        .on_click(move |_, win, cx| save_report(text.clone(), win, cx)),
                ),
            )
    });
    export
}

fn save_report(text: Arc<String>, win: &mut Window, cx: &mut App) {
    let home = std::env::home_dir().unwrap_or_default();
    let picker = cx.prompt_for_new_path(&home, Some("itinavis-ssh.txt"));
    win.spawn(cx, async move |cx| {
        let result = match picker.await {
            Ok(Ok(Some(path))) => cx
                .background_spawn(async move { fs::write(path, text.as_bytes()) })
                .await
                .is_ok(),
            Ok(Err(_)) => false,
            _ => return,
        };
        let _ = cx.update(|win, cx| {
            let message = if result {
                Notification::success(label("terminal.ssh_log.saved"))
            } else {
                Notification::error(label("terminal.ssh_log.write_error"))
            };
            win.push_notification(message, cx);
        });
    })
    .detach();
}

#[cfg(all(test, windows))]
pub(crate) fn sample_report(win: &mut Window, cx: &mut App) {
    let start = 1_798_535_000_000;
    let mut log = Incident::at(
        ConnectionLog {
            started_ms: start,
            last_reply_ms: Some(start + 30_040),
            interval_secs: 30,
            limit: 2,
            missed: 2,
            events: vec![
                (start + 30_000, ConnectionEvent::Probe),
                (start + 60_040, ConnectionEvent::Probe),
                (start + 90_040, ConnectionEvent::Missed(1)),
                (start + 90_040, ConnectionEvent::Probe),
                (start + 120_040, ConnectionEvent::Missed(2)),
                (start + 120_040, ConnectionEvent::Timeout),
            ],
            ..Default::default()
        },
        Some(&SessionEnd::KeepaliveTimeout {
            missed: 2,
            limit: 2,
        }),
        start + 120_040,
    );
    log.trace.plugin_version = log.app_version;
    log.number = start as u64 + 120_040;
    log.attempts.push((start + 124_520, Retry::Connected));
    open_report(&[log], win, cx);
}
