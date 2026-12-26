//! A busy PTY must leave time for keystrokes, timers and the next frame.
use super::*;
use std::{
    future::poll_fn,
    task::Poll,
    time::{Duration, Instant},
};

const BATCH_BYTES: usize = 32 * 1024;
const BATCH_CHUNKS: usize = 64;

// vt100 0.16 understands CUP but ignores its HVP synonym. Keep only the
// prefix state across reads so a split sequence needs no extra buffer.
#[derive(Default, Clone, Copy)]
pub(super) enum CursorSequence {
    #[default]
    Text,
    Escape,
    Coordinates,
}

impl CursorSequence {
    fn normalize(&mut self, data: &mut [u8]) {
        for byte in data {
            *self = match (*self, *byte) {
                (_, 0x1b) => Self::Escape,
                (Self::Escape, b'[') | (Self::Coordinates, b'0'..=b'9' | b';') => Self::Coordinates,
                (Self::Coordinates, b'f') => {
                    *byte = b'H';
                    Self::Text
                }
                _ => Self::Text,
            };
        }
    }
}

impl Shell {
    // Keep the parser and the input modes it drives on the same thread.
    // Preserve packet boundaries for the recording, inspector and VT replies;
    // only publish the final screen and working directory of a burst.
    pub(super) fn consume(
        &mut self,
        first: Vec<u8>,
        reader: &async_channel::Receiver<Vec<u8>>,
        cx: &mut Context<Self>,
    ) -> Option<(WeakEntity<Workspace>, bool)> {
        let started = Instant::now();
        let mut bytes = 0;
        let mut chunks = 0;
        let mut data = first;
        loop {
            self.record_output(&data);
            if let Some(hex) = &self.hex {
                hex.update(cx, |view, cx| view.append(&data, cx));
            }
            bytes += data.len();
            self.decoder.decode(self.encoding(), &mut data);
            self.parser
                .callbacks_mut()
                .cursor_sequence
                .normalize(&mut data);
            self.parser.process(&data);
            let replies = std::mem::take(&mut self.parser.callbacks_mut().replies);
            if !replies.is_empty()
                && let Some(packet) = self.encoding().encode(replies)
                && let Err(error) = self.terminal.send(packet)
            {
                self.error = Some(error.to_string());
            }
            chunks += 1;
            if bytes >= BATCH_BYTES
                || chunks >= BATCH_CHUNKS
                || started.elapsed() >= Duration::from_millis(2)
            {
                break;
            }
            let Ok(next) = reader.try_recv() else { break };
            data = next;
        }
        self.display.invalidate();
        let changed = std::mem::take(&mut self.parser.callbacks_mut().changed);
        let bell_bytes = std::mem::take(&mut self.parser.callbacks_mut().bell_bytes);
        if self.locked() {
            return None;
        }
        if bell_bytes > 0 {
            self.alerts.bell(cx);
        }
        cx.notify();
        // A bell alone is neither unread text nor a reason to leave scrollback.
        let has_output = bytes > bell_bytes;
        if has_output {
            self.refresh_search(false, cx);
        }
        self.alerts.new_output |= has_output && self.parser.screen().scrollback() > 0;
        let newly_unread = has_output
            && !self.unread
            && self.owner.upgrade().is_some_and(|owner| {
                let w = owner.read(cx);
                let visible = w.groups.values().any(|g| {
                    (!w.solo || g.active == w.active)
                        && w.files.get(&g.active).is_some_and(|slot| {
                            slot.terminal_tab
                                && slot.attempt.is_none()
                                && slot
                                    .shell
                                    .as_ref()
                                    .is_some_and(|s| s.entity_id() == cx.entity_id())
                        })
                });
                !visible
            });
        self.unread |= newly_unread;
        (changed || newly_unread).then(|| (self.owner.clone(), changed && self.auto_files))
    }
}

// recv().await is immediately ready under sustained output. Normally give
// another task a turn. During live resizing Windows drains the runnable
// queue until empty before painting. Break even that loop under saturation.
pub(super) async fn yield_to_input(consecutive: &mut u8, cx: &mut AsyncApp) {
    *consecutive += 1;
    if *consecutive >= 8 {
        *consecutive = 0;
        cx.background_executor()
            .timer(Duration::from_millis(1))
            .await;
        return;
    }
    let mut yielded = false;
    poll_fn(|cx| {
        if yielded {
            Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::Directory;
    #[test]
    fn hvp_places_each_row_even_across_packet_boundaries() {
        let frame = b"\x1b[?1049h\x1b[3;6fPID\x1b[1;2fcpu\x1b[3;12f42\x1b[2;1f[4;2foo";
        for split in 0..=frame.len() {
            let mut parser = vt100::Parser::new_with_callbacks(4, 20, 0, Directory::default());
            let mut bytes = frame.to_vec();
            let (head, tail) = bytes.split_at_mut(split);
            for chunk in [head, tail] {
                parser.callbacks_mut().cursor_sequence.normalize(chunk);
                parser.process(chunk);
            }
            assert_eq!(parser.screen().contents(), " cpu\n[4;2foo\n     PID   42");
        }
    }
}
