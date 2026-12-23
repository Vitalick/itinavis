use super::*;
use std::time::Duration;

const INTERVAL: Duration = Duration::from_millis(150);

pub(super) struct Packet {
    recipient: Recipient,
    bytes: Vec<u8>,
}

pub(super) enum Message<'a> {
    Command(&'a str),
    Draft(&'a str),
    Key(&'a Keystroke),
}

impl Message<'_> {
    fn encode(&self, shell: &Shell) -> Option<Vec<u8>> {
        match self {
            Self::Key(k) => shell.keymap.encode(
                k,
                shell.parser.screen().application_cursor(),
                shell.terminal.emulation(),
            ),
            Self::Draft(text) => Some(clipboard_text(text).into_bytes()),
            Self::Command(text) => {
                let mut text = clipboard_text(text).replace('\n', "\r");
                if !text.ends_with('\r') {
                    text.push('\r');
                }
                Some(text.into_bytes())
            }
        }
    }
}

impl Dispatch {
    fn session(&self, target: &Recipient, cx: &Context<Self>) -> Result<Entity<Shell>, String> {
        self.owner
            .upgrade()
            .and_then(|owner| {
                let w = owner.read(cx);
                if w.active != self.active
                    || w.command_dispatch
                        .as_ref()
                        .is_none_or(|bar| bar.entity_id() != cx.entity_id())
                {
                    return None;
                }
                target
                    .live(w, cx)
                    .filter(|s| s.read(cx).terminal.can_send())
            })
            .ok_or_else(|| format!("{} · {}", label("terminal.unavailable"), target.name))
    }

    fn send_packet(&self, packet: Packet, cx: &mut Context<Self>) -> Result<(), String> {
        let session = self.session(&packet.recipient, cx)?;
        session.update(cx, |s, cx| {
            s.send(packet.bytes, cx);
            if let Some(error) = &s.error {
                Err(format!("{} · {error}", packet.recipient.name))
            } else {
                Ok(())
            }
        })
    }

    pub(super) fn deliver(
        &mut self,
        message: Message<'_>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        // Preflight every recipient, including back-pressure and individual
        // keymaps. Never send the first byte if a target is already unavailable.
        let mut batch = VecDeque::new();
        for r in self.selected() {
            let session = self.session(r, cx)?;
            let bytes = message
                .encode(session.read(cx))
                .ok_or_else(|| label("terminal.unsupported_key"))?;
            if session.read(cx).encoding().encode(bytes.clone()).is_none() {
                return Err(format!(
                    "{} · {}",
                    r.name,
                    label("terminal.encoding.invalid")
                ));
            }
            if !bytes.is_empty() {
                batch.push_back(Packet {
                    recipient: r.clone(),
                    bytes,
                });
            }
        }
        if self.selected().next().is_none() {
            return Err(label("terminal.missing"));
        }
        let mut delivered = Vec::new();
        while let Some(packet) = batch.pop_front() {
            let name = packet.recipient.name.clone();
            if let Err(error) = self.send_packet(packet, cx) {
                return Err(format!(
                    "{error} · {} ({}) {}",
                    label("terminal.queued"),
                    delivered.len(),
                    delivered.join(", ")
                ));
            }
            delivered.push(name);
            if self.serial && !batch.is_empty() {
                self.enqueue(batch, cx);
                break;
            }
        }
        Ok(())
    }

    // One timer for the entire stream. Preserve keystroke order for equal
    // deadlines, including several keys arriving within the same 150 ms.
    fn enqueue(&mut self, batch: VecDeque<Packet>, cx: &mut Context<Self>) {
        let start = self.pending.is_empty();
        let mut due = cx.background_executor().now();
        for packet in batch {
            due += INTERVAL;
            let index = self.pending.partition_point(|(at, _)| *at <= due);
            self.pending.insert(index, (due, packet));
        }
        if !start {
            return;
        }
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let mut delay = INTERVAL;
            loop {
                cx.background_executor().timer(delay).await;
                let Ok(Some(next)) = owner.update(cx, |form, cx| form.advance(cx)) else {
                    break;
                };
                delay = next;
            }
        })
        .detach();
    }

    fn advance(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        while let Some((at, _)) = self.pending.front() {
            let delay = at.saturating_duration_since(cx.background_executor().now());
            if !delay.is_zero() {
                return Some(delay);
            }
            let (_, packet) = self.pending.pop_front()?;
            if let Err(error) = self.send_packet(packet, cx) {
                self.error = Some(format!(
                    "{} · {error}",
                    label("command.dispatch.series_cancel")
                ));
                self.direct = false;
                self.preview.clear();
                self.pending.clear();
                break;
            }
        }
        cx.notify();
        None
    }
}
