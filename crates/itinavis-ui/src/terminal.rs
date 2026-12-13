use super::*;
use itinavis_ssh::Terminal;
use itinavis_terminal::{Palette, Scheme};
use percent_encoding::percent_decode_str;
use std::{path::Path, sync::LazyLock};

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
    scheme: Scheme,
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
            scheme: Scheme::default(),
            pending: None,
            error: None,
            closed: false,
            _read: task,
        }
    }

    pub(super) fn scheme(&self) -> Scheme {
        self.scheme
    }

    pub(super) fn set_scheme(&mut self, scheme: Scheme, cx: &mut Context<Self>) {
        if self.scheme != scheme {
            self.scheme = scheme;
            cx.notify();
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

fn palette(scheme: Scheme, cx: &App) -> Palette {
    let theme = cx.theme();
    let packed = |color: Hsla| {
        let c = color.to_rgb();
        let [r, g, b] = [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8);
        u32::from_be_bytes([0, r, g, b])
    };
    scheme.palette(
        packed(theme.foreground),
        packed(theme.background),
        theme.is_dark(),
    )
}

fn screen_text(screen: &vt100::Screen, connected: bool, palette: &Palette) -> Div {
    let (text, runs) = palette.render(screen, connected);
    let plain = palette.plain();
    let highlights = runs.into_iter().map(|(range, style)| {
        let highlight = HighlightStyle {
            color: Some(rgb(style.foreground()).into()),
            background_color: (style.background() != plain.background())
                .then(|| rgb(style.background()).into()),
            font_weight: style.is_bold().then_some(FontWeight::BOLD),
            ..Default::default()
        };
        (range, highlight)
    });
    div()
        .overflow_hidden()
        .font_family(if cfg!(windows) {
            "Consolas"
        } else {
            "monospace"
        })
        .text_sm()
        .line_height(rems(1.25))
        .whitespace_nowrap()
        .child(StyledText::new(text).with_highlights(highlights))
}

pub(super) fn preview(scheme: Scheme, cx: &App) -> impl IntoElement + use<> {
    static SAMPLE: LazyLock<vt100::Parser> = LazyLock::new(|| {
        let mut parser = vt100::Parser::new(3, 32, 0);
        parser.process(
            b"\x1b[32muser@host\x1b[0m:\x1b[1;34m~/src\x1b[0m$ ls\r\n\
            \x1b[34massets/\x1b[0m  main.rs  \x1b[31mlog.tar\x1b[0m\r\n$ ",
        );
        parser
    });
    let palette = palette(scheme, cx);
    screen_text(SAMPLE.screen(), true, &palette)
        .px_3()
        .py_2()
        .rounded(cx.theme().radius)
        .bg(rgb(palette.plain().background()))
        .text_color(rgb(palette.plain().foreground()))
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let focused = self.focus.is_focused(window);
        let palette = palette(self.scheme, cx);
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
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .px_3()
            .py_1()
            .track_focus(&self.focus)
            .bg(rgb(palette.plain().background()))
            .text_color(rgb(palette.plain().foreground()))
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
                screen_text(screen, !self.closed, &palette)
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(measure),
            )
            .when(self.closed, |d| d.child(label("disconnected")))
            .when_some(self.error.clone().filter(|_| !self.closed), |d, e| {
                d.child(e)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Directory, Path, Scheme, change_dir, palette};
    use gpui_kit::{TestAppContext, rgb};

    #[test]
    fn f2_reaches_the_shell_in_both_cursor_modes() {
        let key = gpui_kit::Keystroke::parse("f2").unwrap();
        for application in [true, false] {
            assert_eq!(super::key_bytes(&key, application).unwrap(), b"\x1bOQ");
        }
    }

    #[gpui_kit::test]
    fn terminal_theme_preserves_the_application_colors(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            for (fg, bg) in [(0x1b1c22, 0xf3f3f3), (0xf1f2f6, 0x202020)] {
                gpui_kit::component::Theme::update(cx, |theme| {
                    theme.colors.foreground = rgb(fg).into();
                    theme.colors.background = rgb(bg).into();
                });
                let plain = palette(Scheme::Theme, cx).plain();
                assert_eq!(plain.foreground(), fg);
                assert_eq!(plain.background(), bg);
            }
        });
    }

    #[test]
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
