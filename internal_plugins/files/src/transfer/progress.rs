use super::{CopyProgress, Entry};
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Issue {
    SameItem,
    File,
    Folder,
    DifferentKinds,
    Failure(io::ErrorKind),
    RemoveAfterCopy(io::ErrorKind),
}

#[derive(Clone, Debug)]
pub struct Question {
    pub id: u64,
    pub issue: Issue,
    pub item: Entry,
    pub target: Option<PathBuf>,
    pub existing: Option<Entry>,
    pub local_target: bool,
    pub detail: String,
}

impl Question {
    pub fn can_compare(&self) -> bool {
        self.issue == Issue::File
            && self.item.metadata.modified.is_some()
            && self
                .existing
                .as_ref()
                .and_then(|e| e.metadata.modified)
                .is_some()
    }
    pub fn allows(&self, decision: &Decision) -> bool {
        match decision {
            Decision::Cancel | Decision::Skip => true,
            Decision::Retry => matches!(self.issue, Issue::Failure(_) | Issue::RemoveAfterCopy(_)),
            Decision::Merge => self.issue == Issue::Folder,
            Decision::Replace => self.issue == Issue::File,
            Decision::Resume => {
                self.local_target
                    && self.issue == Issue::File
                    && self
                        .existing
                        .as_ref()
                        .and_then(|e| e.size)
                        .zip(self.item.size)
                        .is_some_and(|(have, total)| have > 0 && have < total)
            }
            Decision::Newer => self.can_compare(),
            Decision::KeepBoth => matches!(
                self.issue,
                Issue::SameItem | Issue::File | Issue::Folder | Issue::DifferentKinds
            ),
            Decision::Rename(_) | Decision::Redirect(_) => {
                self.target.is_some() && !matches!(self.issue, Issue::RemoveAfterCopy(_))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Skip,
    Cancel,
    Retry,
    Merge,
    Replace,
    Resume,
    Newer,
    KeepBoth,
    Rename(String),
    Redirect(PathBuf),
}

#[derive(Clone)]
pub struct Answer {
    pub decision: Decision,
    pub all: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Cancelled,
    Retried,
    Skipped,
    Failed,
    KeptSource,
}

#[derive(Clone)]
pub struct LogItem {
    pub path: PathBuf,
    pub target: Option<PathBuf>,
    pub outcome: Outcome,
    pub detail: String,
}

#[derive(Clone, Default)]
pub struct Stats {
    pub current: PathBuf,
    /// Byte offset in the batch at the start of this file and its known size.
    pub(super) file: Option<(u64, Option<u64>)>,
    pub skipped: u64,
    pub failed: u64,
    pub kept: u64,
    pub count: usize,
}

impl Stats {
    /// In-file progress shares the transfer byte counter, including retries,
    /// resumed prefixes, instant moves and server-side copy callbacks.
    pub fn file_bytes(&self, transferred: u64) -> Option<(u64, Option<u64>)> {
        let (start, total) = self.file?;
        Some((
            transferred
                .saturating_sub(start)
                .min(total.unwrap_or(u64::MAX)),
            total,
        ))
    }
}

#[derive(Default)]
pub(super) struct Control {
    pub paused: bool,
    pub pause_generation: u64,
    pub cancelled: bool,
    pub question: Option<Question>,
    answer: Option<Answer>,
    sequence: u64,
}

impl CopyProgress {
    /// Sample the current item and byte counts together. The worker must
    /// publish the next file under this same lock before advancing its bytes.
    pub fn snapshot(&self) -> (Stats, (u64, Option<u64>)) {
        let stats = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        (stats.clone(), self.bytes())
    }

    pub fn stats(&self) -> Stats {
        self.stats.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn log_count(&self) -> usize {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn log_entries(&self, range: std::ops::Range<usize>) -> Vec<LogItem> {
        let log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        log.get(range).unwrap_or_default().to_vec()
    }

    pub(super) fn record(
        &self,
        item: &Entry,
        target: Option<&Path>,
        outcome: Outcome,
        detail: String,
    ) {
        let mut stats = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        match outcome {
            Outcome::Skipped => stats.skipped += 1,
            Outcome::Failed => stats.failed += 1,
            Outcome::KeptSource => stats.kept += 1,
            Outcome::Completed | Outcome::Cancelled | Outcome::Retried => {}
        }
        drop(stats);
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(LogItem {
                path: item.path.clone(),
                target: target.map(Path::to_owned),
                outcome,
                detail,
            });
    }

    pub fn question(&self) -> Option<Question> {
        self.control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .question
            .clone()
    }
    pub fn waiting(&self) -> bool {
        self.control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .question
            .is_some()
    }
    /// A stale dialog may answer neither the next file nor a new version of this file.
    pub fn answer(&self, id: u64, answer: Answer) -> bool {
        let mut state = self.control.lock().unwrap_or_else(|e| e.into_inner());
        if !state
            .question
            .as_ref()
            .is_some_and(|q| q.id == id && q.allows(&answer.decision))
        {
            return false;
        }
        if answer.decision == Decision::Cancel {
            state.cancelled = true;
        }
        state.question = None;
        state.answer = Some(answer);
        self.wake.notify_all();
        true
    }
    pub(super) fn ask(&self, mut question: Question) -> io::Result<Answer> {
        let mut state = self.control.lock().unwrap_or_else(|e| e.into_inner());
        if state.cancelled {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        state.sequence += 1;
        question.id = state.sequence;
        state.question = Some(question);
        let mut state = self
            .wake
            .wait_while(state, |s| !s.cancelled && (s.answer.is_none() || s.paused))
            .unwrap_or_else(|e| e.into_inner());
        if state.cancelled {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        state
            .answer
            .take()
            .ok_or_else(|| io::ErrorKind::BrokenPipe.into())
    }
}
