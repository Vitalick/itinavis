//! Opt-in inspection of the incoming stream only. Keep the VT parser running
//! independently. Never feed inspected bytes to a text widget as control codes.
use super::*;
use std::fmt::Write as _;
use zeroize::Zeroizing;

const LIMIT: usize = 8 * 1024;
const PAGE: usize = 256;

#[derive(Clone, Default)]
struct Buffer {
    bytes: Zeroizing<Vec<u8>>,
    total: u64,
}

impl Buffer {
    fn append(&mut self, data: &[u8]) {
        self.total = self.total.saturating_add(data.len() as u64);
        let suffix = &data[data.len().saturating_sub(LIMIT)..];
        let discard = (self.bytes.len() + suffix.len()).saturating_sub(LIMIT);
        self.bytes.drain(..discard);
        self.bytes.extend_from_slice(suffix);
    }

    fn page(&self, index: usize) -> String {
        let end = self.bytes.len().saturating_sub(index.saturating_mul(PAGE));
        let start = end.saturating_sub(PAGE);
        let absolute = self.total - (self.bytes.len() - start) as u64;
        let mut output = String::new();
        for (row, chunk) in self.bytes[start..end].chunks(16).enumerate() {
            if row > 0 {
                output.push('\n');
            }
            write!(output, "{:08X}  ", absolute + (row * 16) as u64).unwrap();
            for byte in chunk {
                write!(output, "{byte:02X} ").unwrap();
            }
            for _ in chunk.len()..16 {
                output.push_str("   ");
            }
            output.push(' ');
            for byte in chunk {
                output.push(if byte.is_ascii_graphic() || *byte == b' ' {
                    char::from(*byte)
                } else {
                    '.'
                });
            }
        }
        output
    }
}

#[derive(Default)]
pub(super) struct Inspector {
    live: Buffer,
    frozen: Option<Buffer>,
    page: usize,
    disconnected: bool,
    cleared: bool,
}

impl Inspector {
    pub(super) fn append(&mut self, data: &[u8], cx: &mut Context<Self>) {
        if self.cleared || self.disconnected {
            return;
        }
        self.live.append(data);
        if self.frozen.is_none() {
            cx.notify();
        }
    }

    pub(super) fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.disconnected = true;
        cx.notify();
    }

    fn displayed(&self) -> &Buffer {
        self.frozen.as_ref().unwrap_or(&self.live)
    }

    fn navigate(&mut self, older: bool) {
        let count = self.displayed().bytes.len().div_ceil(PAGE);
        if older && self.page + 1 < count {
            self.frozen.get_or_insert_with(|| self.live.clone());
            self.page += 1;
        } else if !older {
            self.page = self.page.saturating_sub(1);
        }
    }

    fn toggle(&mut self) {
        if self.frozen.take().is_none() {
            self.frozen = Some(self.live.clone());
        }
        self.page = 0;
    }

    fn clear(&mut self) {
        self.live = Buffer::default();
        self.frozen = None;
        self.page = 0;
    }
}

impl Shell {
    pub(super) fn end_inspection(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.hex.take() {
            view.update(cx, |view, cx| {
                view.clear();
                view.cleared = true;
                cx.notify();
            });
        }
    }

    pub(super) fn confirm_hex(&self, win: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || self.closed || self.hex.is_some() {
            return;
        }
        let owner = cx.weak_entity();
        let epoch = self.epoch;
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            dialog
                .confirm()
                .title(label("terminal.hex.title"))
                .child(label("terminal.hex.warning"))
                .footer(commands::buttons("common.start"))
                .on_ok(move |_, win, cx| {
                    let owner = owner.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |s, cx| s.inspect(epoch, win, cx));
                    });
                    true
                })
        });
    }

    fn inspect(&mut self, epoch: u64, win: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || self.closed || self.hex.is_some() || self.epoch != epoch {
            return;
        }
        let owner = cx.weak_entity();
        let view = cx.new(|_| Inspector::default());
        let id = view.entity_id();
        self.hex = Some(view.clone());
        win.open_dialog(cx, move |dialog, win, _| {
            let owner = owner.clone();
            dialog
                .title(label("terminal.hex.title"))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 52.))
                .child(view.clone())
                .on_close(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if s.hex.as_ref().is_some_and(|v| v.entity_id() == id) {
                            s.end_inspection(cx);
                        }
                    });
                })
        });
    }
}

impl Render for Inspector {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.cleared {
            return div().child(label("terminal.lock.locked"));
        }
        let buffer = self.displayed();
        let text = if buffer.bytes.is_empty() {
            label(if self.disconnected {
                "terminal.disconnected"
            } else {
                "terminal.hex.wait"
            })
        } else {
            buffer.page(self.page)
        };
        let pause = if self.frozen.is_some() {
            "common.resume"
        } else {
            "common.pause"
        };
        let mut controls = div().flex().flex_wrap().gap_2().items_center().child(
            Button::new("hex-pause")
                .small()
                .label(label(pause))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.toggle();
                    cx.notify();
                })),
        );
        for (key, older, disabled) in [
            (
                "terminal.hex.previous",
                true,
                (self.page + 1) * PAGE >= buffer.bytes.len(),
            ),
            ("terminal.hex.next", false, self.page == 0),
        ] {
            controls = controls.child(
                Button::new(key)
                    .small()
                    .label(label(key))
                    .disabled(disabled)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.navigate(older);
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                controls
                    .child(
                        Button::new("hex-clear")
                            .small()
                            .label(label("terminal.hex.clear"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.clear();
                                cx.notify();
                            })),
                    )
                    .child(itinavis_files_ui::format_size(buffer.total, true))
                    .when(self.disconnected, |d| {
                        d.child(label("terminal.disconnected"))
                    }),
            )
            .child(
                div()
                    .id("hex-content")
                    .overflow_scroll()
                    .max_h(win.viewport_size().height * 0.53)
                    .child(
                        div()
                            .font_family(FONT)
                            .whitespace_nowrap()
                            .line_height(rems(1.25))
                            .child(text),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Buffer, Inspector, LIMIT, PAGE};

    #[test]
    fn hex_dump_preserves_raw_boundaries_and_prints_safe_ascii() {
        let mut buffer = Buffer::default();
        buffer.append(&[b'A', 0x1b]);
        buffer.append(&[0x0a, 0x80, 0xff, b' ']);
        let text = buffer.page(0);
        assert!(text.starts_with("00000000  41 1B 0A 80 FF 20 "));
        assert!(text.ends_with("A.... "));
        assert!(!text.contains(['\n', '\x1b']));
        buffer.append(&vec![0; LIMIT + 2]);
        assert_eq!(buffer.bytes.len(), LIMIT);
        assert!(buffer.page(LIMIT / PAGE - 1).starts_with("00000008  00"));
        assert!(buffer.page(LIMIT / PAGE).is_empty());
    }

    #[test]
    fn frozen_pages_do_not_shift_on_new_output_and_clear_drops_both_copies() {
        let mut view = Inspector::default();
        view.live.append(&[b'A'; PAGE]);
        view.live.append(&[b'B'; PAGE]);
        view.navigate(true);
        assert!(view.displayed().page(view.page).starts_with("00000000  41"));
        view.live.append(&[b'C'; PAGE]);
        view.navigate(false);
        assert!(view.displayed().page(view.page).starts_with("00000100  42"));
        view.toggle();
        assert!(view.displayed().page(view.page).starts_with("00000200  43"));
        view.toggle();
        view.clear();
        assert!(view.frozen.is_none());
        assert!(view.live.bytes.is_empty());
    }
}
