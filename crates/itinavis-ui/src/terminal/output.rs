//! A busy PTY must leave time for keystrokes, timers and the next frame.
use super::*;
use std::{
    future::poll_fn,
    task::Poll,
    time::{Duration, Instant},
};

const BATCH_BYTES: usize = 32 * 1024;
const BATCH_CHUNKS: usize = 64;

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
            self.parser.process(&data);
            let replies = std::mem::take(&mut self.parser.callbacks_mut().replies);
            if !replies.is_empty()
                && let Err(error) = self.terminal.send(replies)
            {
                self.error = Some(error.to_string());
            }
            bytes += data.len();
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
