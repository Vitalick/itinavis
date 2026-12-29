use super::*;
use itinavis_terminal::SessionEnd;

// Server messages and custom signal names are untrusted plain text. Keep them
// out of the VT parser, the recording and the terminal's selection.
fn detail(text: &str) -> String {
    text.chars()
        .take(512)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(super) fn limit_message(missed: u32, limit: u8) -> String {
    label("terminal.end.limit")
        .replace("{missed}", &missed.to_string())
        .replace("{limit}", &limit.to_string())
}

fn message(reason: Option<&SessionEnd>, local: bool, stream: Option<&str>) -> String {
    match reason {
        Some(SessionEnd::Exited(code)) => {
            let result = label(if *code == 0 {
                "terminal.end.normal"
            } else {
                "terminal.end.error"
            });
            format!("{result} · {} {code}", label("terminal.exit_code"))
        }
        Some(SessionEnd::Signaled {
            signal, message, ..
        }) => {
            let result = format!("{} {}", label("terminal.end.signal"), detail(signal));
            let message = detail(message);
            if message.is_empty() {
                result
            } else {
                format!("{result} · {message}")
            }
        }
        Some(SessionEnd::ServerDisconnected(reason)) => {
            format!("{} · {}", label("terminal.end.ssh_server"), detail(reason))
        }
        Some(SessionEnd::ConnectionClosed) => label("terminal.end.ssh_connection"),
        Some(SessionEnd::PluginFailed(error)) => {
            format!("{} · {}", label("terminal.end.plugin"), detail(error))
        }
        Some(SessionEnd::Network { message, .. }) => {
            format!("{} · {}", label("terminal.end.network"), detail(message))
        }
        Some(SessionEnd::KeepaliveTimeout { missed, limit }) => limit_message(*missed, *limit),
        Some(SessionEnd::TimedOut) => {
            format!(
                "{} · {}",
                stream.unwrap_or("SSH"),
                label("terminal.end.timeout")
            )
        }
        Some(SessionEnd::Failed(error)) => {
            let context = if let Some(protocol) = stream {
                format!("{protocol} · {}", label("terminal.end.stream_error"))
            } else if local {
                label("terminal.end.local_error")
            } else {
                label("terminal.end.ssh_error")
            };
            format!("{context} · {}", detail(error))
        }
        None => match stream {
            Some(protocol) => format!("{protocol} · {}", label("terminal.end.stream")),
            None if local => label("terminal.end.local"),
            None => label("terminal.end.ssh_channel"),
        },
    }
}

impl Shell {
    pub(super) fn ssh_reconnect_tab(&self, cx: &Context<Self>) -> Option<PaneId> {
        if !self.closed || self.locked() || self.local.is_some() || self.stream.is_some() {
            return None;
        }
        let owner = self.owner.upgrade()?;
        let w = owner.read(cx);
        let slot = w.files.get(&w.active)?;
        (slot.terminal_tab
            && slot.shell.as_ref()?.entity_id() == cx.entity_id()
            && slot.session.as_ref()?.has_ssh_transport()
            && slot.attempt.is_none()
            && slot.resume.is_none()
            && slot.resume_state.get().is_none()
            && !slot.pane.read(cx).path_locked())
        .then_some(w.active)
    }

    pub(super) fn reconnect_ssh(&self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.ssh_reconnect_tab(cx) else {
            return;
        };
        if !self.focus.is_focused(win) || win.has_active_dialog(cx) {
            return;
        }
        // The tab action reads this shell to check its lock and channel.
        // Release the key handler's borrow, then recheck the original target.
        let owner = self.owner.clone();
        let shell = cx.entity();
        win.defer(cx, move |win, cx| {
            if !shell.read(cx).focus.is_focused(win) || win.has_active_dialog(cx) {
                return;
            }
            let _ = owner.update(cx, |w, cx| {
                if w.active == tab
                    && w.files.get(&tab).and_then(|slot| slot.shell.as_ref()) == Some(&shell)
                    && w.can_reconnect_tab(tab, cx)
                {
                    w.reconnect_tab(tab, win, cx);
                }
            });
        });
    }

    pub(super) fn session_end_message(&self) -> String {
        let mut text = message(
            self.terminal.end_reason(),
            self.local.is_some(),
            self.stream_protocol(),
        );
        if matches!(
            self.terminal.end_reason(),
            None | Some(SessionEnd::ConnectionClosed)
        ) && let Some(last) = self.ssh_log.last_event()
        {
            text.push_str(&format!(" · {last}"));
        }
        text
    }

    // Resizing the VT grid for a footer discards its bottom rows. Instead,
    // keep the final grid intact and scroll the last occupied row into view.
    pub(super) fn final_output(&self, grid: Div, line_height: Pixels) -> impl IntoElement {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let occupied = (0..rows)
            .rev()
            .find(|&row| {
                (0..cols).any(|col| {
                    screen
                        .cell(row, col)
                        .is_some_and(|cell| cell.has_contents())
                })
            })
            .map_or(1, |row| row + 1);
        div()
            .id("terminal-final-output")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .track_scroll(&self.final_scroll)
            .child(
                grid.h(line_height * f32::from(occupied))
                    .min_w(px(self.pointer.grid.get().width * f32::from(cols))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{SessionEnd, label, message};

    #[test]
    fn terminal_session_end_distinguishes_exit_signal_and_connection_loss() {
        let shell = |reason: &SessionEnd| message(Some(reason), false, None);
        for (code, key) in [(0, "terminal.end.normal"), (7, "terminal.end.error")] {
            let text = message(Some(&SessionEnd::Exited(code)), true, None);
            assert!(text.contains(&label(key)));
            assert!(text.ends_with(&code.to_string()));
            assert_eq!(shell(&SessionEnd::Exited(code)), text);
        }
        let signal = SessionEnd::Signaled {
            signal: "KILL".into(),
            code: Some(137),
            message: String::new(),
        };
        assert!(shell(&signal).contains("KILL"));
        assert_eq!(
            message(None, false, None),
            label("terminal.end.ssh_channel")
        );
        assert_eq!(
            shell(&SessionEnd::ConnectionClosed),
            label("terminal.end.ssh_connection")
        );
        assert!(shell(&SessionEnd::TimedOut).contains(&label("terminal.end.timeout")));
        let expired = shell(&SessionEnd::KeepaliveTimeout {
            missed: 3,
            limit: 3,
        });
        assert_eq!(expired.matches('3').count(), 2);
        assert!(
            shell(&SessionEnd::PluginFailed("read".into())).contains(&label("terminal.end.plugin"))
        );
        let reset = shell(&SessionEnd::Network {
            message: "reset".into(),
            code: None,
        });
        assert!(reset.contains(&label("terminal.end.network")) && reset.contains("reset"));
        let text = shell(&SessionEnd::ServerDisconnected(
            "maintenance\r\n\x1b".into(),
        ));
        assert!(text.contains("maintenance"));
        assert!(!text.chars().any(char::is_control));
        let stream = message(
            Some(&SessionEnd::Failed("reset".into())),
            false,
            Some("TCP"),
        );
        assert!(stream.contains("TCP") && stream.contains("reset"));
        assert!(message(None, false, Some("TELNET")).contains("TELNET"));
    }
}
