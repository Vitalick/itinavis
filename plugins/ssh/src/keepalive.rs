//! Observe transport progress without inspecting packet contents. One clock per
//! authenticated SSH connection, shared by every PTY, forward and file channel.
use super::{HostKey, Transport, client};
use itinavis_terminal::{ConnectionEvent as Event, ConnectionLog, SessionEnd, timestamp_ms};
use std::{
    io,
    pin::Pin,
    sync::{Arc, Mutex, OnceLock, Weak},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    time::{Instant, Sleep, sleep},
};

#[derive(Default)]
pub(super) struct Monitor {
    pub end: OnceLock<SessionEnd>,
    client: OnceLock<Weak<client::Handle<HostKey>>>,
    log: Mutex<ConnectionLog>,
}

impl Monitor {
    pub fn new(options: Transport<'_>) -> Self {
        Self {
            log: Mutex::new(ConnectionLog {
                interval_secs: options.keepalive().map_or(0, |d| d.as_secs() as u32),
                limit: options.keepalive_max.unwrap_or(6),
                started_ms: timestamp_ms(),
                plugin_version: [
                    env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap(),
                    env!("CARGO_PKG_VERSION_MINOR").parse().unwrap(),
                    env!("CARGO_PKG_VERSION_PATCH").parse().unwrap(),
                ],
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    pub fn authenticated(&self, handle: &Arc<client::Handle<HostKey>>) {
        let _ = self.client.set(Arc::downgrade(handle));
    }

    pub fn snapshot(&self) -> ConnectionLog {
        let mut log = self.log.lock().unwrap();
        log.trim(timestamp_ms());
        log.clone()
    }

    pub fn record(&self, event: Event) {
        push(&mut self.log.lock().unwrap(), event);
    }

    fn received(&self) {
        let mut log = self.log.lock().unwrap();
        log.last_reply_ms = Some(timestamp_ms());
        if log.missed != 0 {
            log.missed = 0;
            push(&mut log, Event::Resumed);
        }
    }

    fn probe(&self, outstanding: bool) -> io::Result<()> {
        let mut log = self.log.lock().unwrap();
        if outstanding {
            let missed = log.missed.saturating_add(1);
            log.missed = missed;
            push(&mut log, Event::Missed(missed));
            let limit = log.limit;
            if limit != 0 && missed >= u32::from(limit) {
                push(&mut log, Event::Timeout);
                let _ = self.end.set(SessionEnd::KeepaliveTimeout { missed, limit });
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        push(&mut log, Event::Probe);
        Ok(())
    }
}

fn push(log: &mut ConnectionLog, event: Event) {
    let now = timestamp_ms();
    log.trim(now);
    if log.events.len() == ConnectionLog::MAX_EVENTS {
        // A short probe interval should not crowd out a recent interruption.
        let index = log
            .events
            .iter()
            .position(|(_, e)| *e == Event::Probe)
            .unwrap_or(0);
        log.events.remove(index);
    }
    log.events.push((now, event));
}

pub(super) struct Observed<S> {
    inner: S,
    monitor: Arc<Monitor>,
    timer: Option<Pin<Box<Sleep>>>,
    interval: Duration,
    last_received: Instant,
    probe: Option<tokio::task::JoinHandle<()>>,
}

impl HostKey {
    pub(super) fn observe<S>(&self, inner: S) -> Observed<S> {
        let interval = Duration::from_secs(self.disconnect.snapshot().interval_secs.into());
        Observed {
            inner,
            monitor: self.disconnect.clone(),
            timer: (!interval.is_zero()).then(|| Box::pin(sleep(interval))),
            interval,
            last_received: Instant::now(),
            probe: None,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Observed<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let before = buf.filled().len();
        // Always prefer newly arrived data, even if a suspended machine also
        // woke the timer. Count only probes that had a full interval to reply.
        match Pin::new(&mut this.inner).poll_read(cx, buf) {
            Poll::Ready(Ok(())) => {
                if buf.filled().len() > before {
                    this.monitor.received();
                    this.last_received = Instant::now();
                    this.probe = None;
                } else if buf.remaining() > 0 {
                    this.monitor.record(Event::Eof);
                }
                return Poll::Ready(Ok(()));
            }
            Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
            Poll::Pending => {}
        }
        let Some(timer) = &mut this.timer else {
            return Poll::Pending;
        };
        if timer.as_mut().poll(cx).is_ready() {
            let now = Instant::now();
            let next = this.last_received + this.interval;
            if now >= next
                && this.probe.as_ref().is_none_or(|task| task.is_finished())
                && let Some(handle) = this.monitor.client.get().and_then(Weak::upgrade)
            {
                this.monitor.probe(this.probe.is_some())?;
                this.probe = Some(tokio::spawn(async move {
                    // The reader owns the transport error and drains any final exit status.
                    let _ = handle.send_keepalive(true).await;
                }));
            }
            timer.as_mut().reset(if next > now {
                next
            } else {
                now + this.interval
            });
            let _ = timer.as_mut().poll(cx);
        }
        Poll::Pending
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Observed<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        // russh shuts down the writer before invoking disconnected(). A
        // secondary shutdown error must not discard the primary failure.
        Pin::new(&mut self.inner).poll_shutdown(cx).map(|result| {
            if let Err(error) = result {
                self.monitor
                    .record(Event::NetworkError(error.raw_os_error()));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unanswered_probes_count_and_recovery_clears_the_counter() {
        let monitor = Monitor::new(Transport::default());
        monitor.probe(false).unwrap();
        monitor.probe(true).unwrap();
        assert_eq!(monitor.snapshot().missed, 1);
        monitor.received();
        assert_eq!(monitor.snapshot().missed, 0);
        assert_eq!(monitor.snapshot().events.last().unwrap().1, Event::Resumed);
        let limit = monitor.snapshot().limit;
        for _ in 1..limit {
            monitor.probe(true).unwrap();
        }
        assert!(monitor.probe(true).is_err());
        assert_eq!(
            monitor.end.get(),
            Some(&SessionEnd::KeepaliveTimeout {
                missed: limit.into(),
                limit
            })
        );
    }

    #[test]
    fn unlimited_misses_keep_a_bounded_history() {
        let monitor = Monitor::new(Transport {
            keepalive_max: Some(0),
            ..Default::default()
        });
        for _ in 0..500 {
            monitor.probe(true).unwrap();
        }
        assert_eq!(monitor.snapshot().events.len(), ConnectionLog::MAX_EVENTS);
        assert_eq!(monitor.snapshot().missed, 500);
        assert!(monitor.end.get().is_none());
    }

    #[test]
    fn rolling_window_keeps_recent_failures_among_frequent_probes() {
        let now = timestamp_ms();
        let mut log = ConnectionLog {
            started_ms: now - 7_200_000,
            last_reply_ms: Some(now - 600_001),
            events: vec![
                (now - 600_001, Event::Missed(1)),
                (now - 600_000, Event::Resumed),
            ],
            ..Default::default()
        };
        log.trim(now);
        assert_eq!(log.started_ms, 0);
        assert_eq!(log.last_reply_ms, None);
        assert_eq!(log.events, [(now - 600_000, Event::Resumed)]);
        push(&mut log, Event::Missed(2));
        for _ in 0..600 {
            push(&mut log, Event::Probe);
        }
        assert!(log.events.iter().any(|(_, e)| *e == Event::Missed(2)));
        assert_eq!(log.events.len(), ConnectionLog::MAX_EVENTS);
    }
}
