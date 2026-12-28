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
    Raw(&'a str),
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
            Self::Raw(text) => Some(text.as_bytes().to_vec()),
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
                    || (!self.manual && !w.files.get(&self.active)?.terminal_tab)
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
        let selected = self.selected().cloned().collect::<Vec<_>>();
        let stagger = matches!(message, Message::Command(_)) && self.stagger_commands(cx);
        self.deliver_to(&selected, &[(Duration::ZERO, message)], stagger, cx)
    }

    pub(super) fn deliver_to(
        &mut self,
        targets: &[Recipient],
        messages: &[(Duration, Message<'_>)],
        stagger: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if targets.is_empty() || self.sending() {
            return Err(label("terminal.missing"));
        }
        // Preflight every recipient, including back-pressure and individual
        // keymaps. Never send the first byte if a target is already unavailable.
        let mut batch = VecDeque::new();
        let mut start = Duration::ZERO;
        for r in targets {
            let session = self.session(r, cx)?;
            for (at, message) in messages {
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
                    batch.push_back((
                        start + *at,
                        Packet {
                            recipient: r.clone(),
                            bytes,
                        },
                    ));
                }
            }
            if stagger {
                start += messages.last().map_or(Duration::ZERO, |(at, _)| *at) + INTERVAL;
            }
        }
        if !stagger && messages.len() > 1 {
            batch.make_contiguous().sort_by_key(|(time, _)| *time);
        }
        let mut delivered = Vec::new();
        while batch.front().is_some_and(|(at, _)| at.is_zero()) {
            let (_, packet) = batch.pop_front().unwrap();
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
        }
        if !batch.is_empty() {
            self.enqueue(batch, cx);
        }
        Ok(())
    }

    // Only a completed command can start a series. A new series cannot
    // start until the previous one finishes or is cancelled.
    fn enqueue(&mut self, batch: VecDeque<(Duration, Packet)>, cx: &mut Context<Self>) {
        debug_assert!(self.pending.is_empty());
        let start = cx.background_executor().now();
        let initial = batch[0].0;
        self.pending
            .extend(batch.into_iter().map(|(at, packet)| (start + at, packet)));
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let mut delay = initial;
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
                self.pending.clear();
                break;
            }
        }
        cx.notify();
        None
    }
}
