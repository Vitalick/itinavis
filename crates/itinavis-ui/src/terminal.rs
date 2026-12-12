use super::*;
use itinavis_ssh::Terminal;
use percent_encoding::percent_decode_str;
use std::path::Path;

#[derive(Default)]
struct Directory {
    path: Option<PathBuf>,
}

fn absolute(path: &str) -> Option<PathBuf> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|p| matches!(p, "." | ".."))
    {
        return None;
    }
    Some(path.into())
}

impl vt100::Callbacks for Directory {
    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        let Some((code, rest)) = params.split_first() else {
            return;
        };
        let joined = rest.join(&b';');
        let Ok(value) = str::from_utf8(&joined) else {
            return;
        };
        let path = match *code {
            b"7" => value
                .strip_prefix("file://")
                .and_then(|v| v.find('/').map(|i| &v[i..]))
                .and_then(|path| percent_decode_str(path).decode_utf8().ok())
                .and_then(|v| absolute(&v)),
            b"777" => value.strip_prefix("itinavis;").and_then(absolute),
            _ => return,
        };
        if path.is_some() {
            self.path = path;
        }
    }
}

fn change_dir(path: &Path) -> Option<Vec<u8>> {
    let raw = path.to_str()?.replace('\\', "/");
    absolute(&raw)?;
    Some(format!("cd '{}'\r", raw.replace('\'', "'\\''")).into_bytes())
}

fn key_bytes(key: &Keystroke, application: bool) -> Option<Vec<u8>> {
    let name = key.key.as_str();
    if key.modifiers.control && name.len() == 1 {
        let c = name.as_bytes()[0].to_ascii_uppercase();
        return (b'@'..=b'_').contains(&c).then(|| vec![c & 31]);
    }
    let bytes = match name {
        "enter" => "\r",
        "backspace" => "\x7f",
        "tab" => "\t",
        "escape" => "\x1b",
        "space" => " ",
        "up" | "down" | "left" | "right" | "home" | "end" => {
            let last = match name {
                "up" => b'A',
                "down" => b'B',
                "right" => b'C',
                "left" => b'D',
                "home" => b'H',
                _ => b'F',
            };
            return Some(vec![27, if application { b'O' } else { b'[' }, last]);
        }
        "delete" => "\x1b[3~",
        "insert" => "\x1b[2~",
        "pageup" => "\x1b[5~",
        "pagedown" => "\x1b[6~",
        "f1" => "\x1bOP",
        "f2" => "\x1bOQ",
        "f3" => "\x1bOR",
        "f4" => "\x1bOS",
        "f5" => "\x1b[15~",
        "f6" => "\x1b[17~",
        "f7" => "\x1b[18~",
        "f8" => "\x1b[19~",
        "f9" => "\x1b[20~",
        "f10" => "\x1b[21~",
        "f11" => "\x1b[23~",
        "f12" => "\x1b[24~",
        _ => key
            .key_char
            .as_deref()
            .or_else(|| (name.chars().count() == 1).then_some(name))?,
    };
    let mut result = bytes.as_bytes().to_vec();
    if key.modifiers.alt {
        result.insert(0, 27);
    }
    Some(result)
}

pub(super) struct Shell {
    pub title: String,
    pub focus: FocusHandle,
    terminal: Terminal,
    parser: vt100::Parser<Directory>,
    pending: Option<PaneId>,
    error: Option<String>,
    closed: bool,
    _read: Task<()>,
}

impl Shell {
    pub fn new(
        terminal: Terminal,
        title: String,
        owner: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let reader = terminal.clone();
        let task = cx.spawn(async move |shell, cx| {
            while let Some(data) = reader.recv().await {
                let Ok(request) = shell.update(cx, |s, cx| {
                    s.parser.process(&data);
                    cx.notify();
                    s.pending
                        .zip(s.parser.callbacks().path.clone())
                        .inspect(|_| s.pending = None)
                }) else {
                    return;
                };
                if let Some((id, path)) = request {
                    let _ = owner.update(cx, |w, cx| {
                        if let Some(slot) = w.files.get(&id)
                            && slot
                                .shell
                                .as_ref()
                                .is_some_and(|s| s.entity_id() == shell.entity_id())
                        {
                            slot.pane.update(cx, |p, cx| p.go_to(path, cx));
                            cx.notify();
                        }
                    });
                }
            }
            let _ = shell.update(cx, |s, cx| {
                s.closed = true;
                cx.notify();
            });
        });
        Self {
            terminal,
            title,
            focus: cx.focus_handle(),
            parser: vt100::Parser::new_with_callbacks(24, 80, 4000, Directory::default()),
            pending: None,
            error: None,
            closed: false,
            _read: task,
        }
    }

    fn send(&mut self, data: Vec<u8>, cx: &mut Context<Self>) {
        self.parser.callbacks_mut().path = None;
        self.parser.screen_mut().set_scrollback(0);
        self.error = self.terminal.send(data).err().map(|e| e.to_string());
        cx.notify();
    }

    pub fn follow(&mut self, id: PaneId, cx: &mut Context<Self>) -> Option<PathBuf> {
        if let Some(path) = self.parser.callbacks().path.clone() {
            return Some(path);
        }
        self.send(
            b"printf '\\033]777;itinavis;%s\\007' \"$PWD\"\r".to_vec(),
            cx,
        );
        if self.error.is_none() {
            self.pending = Some(id);
        }
        None
    }

    pub fn cd(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(bytes) = change_dir(path) {
            self.send(bytes, cx);
        } else {
            self.error = Some(label("invalid_path"));
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.control && key.modifiers.shift && key.key == "v" {
            if let Some(mut text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                if self.parser.screen().bracketed_paste() {
                    text.retain(|c| c != '\x1b');
                    text = format!("\x1b[200~{text}\x1b[201~");
                }
                self.send(text.into_bytes(), cx);
            }
        } else if let Some(bytes) = key_bytes(key, self.parser.screen().application_cursor()) {
            self.send(bytes, cx);
        }
        cx.stop_propagation();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let (y, x) = screen.cursor_position();
        let focused = self.focus.is_focused(window);
        let cursor = !screen.hide_cursor() && !self.closed && screen.scrollback() == 0;
        let view = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, _| {
                let rem = f32::from(window.rem_size());
                let lines = (f32::from(bounds.size.height) / (rem * 1.25)).clamp(2., 300.) as u16;
                let columns = (f32::from(bounds.size.width) / (rem * 0.55)).clamp(10., 600.) as u16;
                if (lines, columns) != (rows, cols) {
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |s, cx| {
                            s.parser.screen_mut().set_size(lines, columns);
                            if let Err(e) = s.terminal.resize(columns, lines) {
                                s.error = Some(e.to_string());
                            }
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let mut text = String::new();
        let mut highlights = Vec::new();
        for row in 0..rows {
            if row != 0 {
                text.push('\n');
            }
            let mut end = text.len();
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let start = text.len();
                if cell.has_contents() {
                    text.push_str(cell.contents());
                } else {
                    text.push(' ');
                }
                let here = cursor && row == y && col == x;
                if here || cell.inverse() || cell.bold() || cell.fgcolor() != vt100::Color::Default
                {
                    let inverse = here || cell.inverse();
                    let color = match cell.fgcolor() {
                        vt100::Color::Idx(1 | 9) => cx.theme().danger,
                        vt100::Color::Idx(2 | 10) => cx.theme().success,
                        vt100::Color::Idx(3 | 11) => cx.theme().warning,
                        vt100::Color::Default => cx.theme().foreground,
                        _ => cx.theme().link,
                    };
                    highlights.push((
                        start..text.len(),
                        HighlightStyle {
                            color: Some(if inverse {
                                cx.theme().background
                            } else {
                                color
                            }),
                            background_color: inverse.then_some(cx.theme().foreground),
                            font_weight: cell.bold().then_some(FontWeight::BOLD),
                            ..Default::default()
                        },
                    ));
                }
                if cell.has_contents()
                    || here
                    || highlights.last().is_some_and(|(r, _)| r.end == text.len())
                {
                    end = text.len();
                }
            }
            text.truncate(end);
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .px_3()
            .py_1()
            .track_focus(&self.focus)
            .bg(cx.theme().background)
            .border_l_2()
            .border_color(if focused {
                cx.theme().link
            } else {
                cx.theme().border
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, win, cx| {
                    win.focus(&s.focus, cx);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(|s, event: &ScrollEvent, _, cx| {
                let offset = s.parser.screen().scrollback();
                let up = event.delta.pixel_delta(px(20.)).y > px(0.);
                s.parser.screen_mut().set_scrollback(if up {
                    offset + 3
                } else {
                    offset.saturating_sub(3)
                });
                cx.notify();
            }))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(measure)
                    .font_family(if cfg!(windows) {
                        "Consolas"
                    } else {
                        "monospace"
                    })
                    .text_sm()
                    .line_height(rems(1.25))
                    .whitespace_nowrap()
                    .child(StyledText::new(text).with_highlights(highlights)),
            )
            .when(self.closed, |d| d.child(label("disconnected")))
            .when_some(self.error.clone().filter(|_| !self.closed), |d, e| {
                d.child(e)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn paths_survive_chunk_boundaries_spaces_and_semicolons() {
        let mut p = vt100::Parser::new_with_callbacks(24, 80, 0, Directory::default());
        p.process(b"\x1b]7;file://node/a%20");
        p.process(b"b/c\x07");
        assert_eq!(p.callbacks_mut().path.take(), Some("/a b/c".into()));
        p.process(b"\x1b]777;itinavis;/tmp/a;b%20\x07");
        assert_eq!(p.callbacks_mut().path.take(), Some("/tmp/a;b%20".into()));
        p.process(b"\x1b]777;itinavis;/../../etc\x07");
        assert!(p.callbacks().path.is_none());
        assert_eq!(change_dir(Path::new("/a'b")).unwrap(), b"cd '/a'\\''b'\r");
        assert!(change_dir(Path::new("/x\ny")).is_none());
    }
}
