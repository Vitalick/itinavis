//! Shared pacing for client-side transfer streams. Renames, server-side
//! copies and progress reconciled from existing data consume no bandwidth.
use super::{CopyProgress, Read, io};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

pub struct TransferRate {
    bytes_per_second: AtomicU64,
    next: Mutex<Instant>,
    changed: Condvar,
}

impl CopyProgress {
    pub fn with_rate(rate: Arc<TransferRate>) -> Self {
        Self {
            rate: Some(rate),
            ..Self::default()
        }
    }
}

impl TransferRate {
    /// A zero limit leaves all connected streams unrestricted.
    pub fn new(kib_per_second: u32) -> Self {
        Self {
            bytes_per_second: AtomicU64::new(u64::from(kib_per_second) * 1024),
            next: Mutex::new(Instant::now()),
            changed: Condvar::new(),
        }
    }

    pub fn set_kib_per_second(&self, kib: u32) {
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        let rate = u64::from(kib) * 1024;
        if rate != self.bytes_per_second.swap(rate, Ordering::Relaxed) {
            *next = Instant::now();
            self.changed.notify_all();
        }
    }

    pub(super) fn read(
        &self,
        reader: &mut impl Read,
        buf: &mut [u8],
        progress: &CopyProgress,
    ) -> io::Result<usize> {
        let rate = self.bytes_per_second.load(Ordering::Relaxed);
        if rate == 0 {
            return reader.read(buf);
        }
        // Use small quanta at slow speeds. Charge the actual read size, not
        // the size requested by the destination or the provider's metadata.
        let chunk = (rate / 20).min(256 * 1024) as usize;
        let size = buf.len().min(chunk);
        let n = reader.read(&mut buf[..size])?;
        if n == 0 {
            return Ok(0);
        }
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        if self.bytes_per_second.load(Ordering::Relaxed) != rate {
            return Ok(n);
        }
        *next = (*next).max(Instant::now()) + Duration::from_secs_f64(n as f64 / rate as f64);
        let due = *next;
        // Accumulate short reads on the shared clock. A timer per small read
        // would impose the platform timer resolution as another speed limit.
        if due.saturating_duration_since(Instant::now()) < Duration::from_millis(4) {
            return Ok(n);
        }
        while self.bytes_per_second.load(Ordering::Relaxed) == rate {
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                break;
            }
            // Condvar releases the shared clock. A paused or cancelled worker
            // never holds the lock while waiting for a UI action.
            let (guard, _) = self
                .changed
                .wait_timeout(next, wait.min(Duration::from_millis(50)))
                .unwrap_or_else(|e| e.into_inner());
            drop(guard);
            progress.checkpoint()?;
            next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::CountingReader;

    fn stream(progress: &CopyProgress) -> CountingReader<'_> {
        CountingReader {
            progress,
            input: Box::new(io::repeat(7)),
            remaining: None,
        }
    }

    #[test]
    fn concurrent_streams_share_one_budget_and_changes_apply_live() {
        let rate = Arc::new(TransferRate::new(10));
        let progress = CopyProgress::with_rate(rate.clone());
        let other = CopyProgress::with_rate(rate.clone());
        let start = Instant::now();
        std::thread::scope(|s| {
            for worker in [&progress, &other] {
                s.spawn(move || stream(worker).read_exact(&mut [0; 1024]).unwrap());
            }
        });
        assert!(start.elapsed() >= Duration::from_millis(190));
        assert_eq!(other.bytes().0, 1024);
        rate.set_kib_per_second(0);
        assert_eq!(stream(&progress).read(&mut [0; 65536]).unwrap(), 65536);
        rate.set_kib_per_second(1);
        assert_eq!(stream(&progress).read(&mut [0; 65536]).unwrap(), 51);
    }

    #[test]
    fn cancelled_transfer_does_not_consume_a_waiting_stream() {
        let progress = CopyProgress::with_rate(Arc::new(TransferRate::new(1)));
        progress.cancel();
        assert_eq!(
            stream(&progress).read(&mut [0; 100]).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
        assert_eq!(progress.bytes().0, 0);
    }
}
