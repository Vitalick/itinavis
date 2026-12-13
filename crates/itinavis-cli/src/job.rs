//! A saved job is inert JSON. No commands, credentials or deletion consent.
use crate::address;
use itinavis_cli::SyncOptions;
use jiff::{Span, Timestamp, Zoned};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
};
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    Once,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub start: String,
    pub repeat: Repeat,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub version: u8,
    pub left: String,
    pub right: String,
    pub options: SyncOptions,
    pub schedule: Option<Schedule>,
}

#[derive(Serialize, Deserialize)]
pub struct ResultState {
    pub completed_at: i64,
    pub last_run: i64,
    pub completed: u64,
    pub next: Option<String>,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid job or zoned schedule")
}

impl Schedule {
    // Always calculate a wall-clock recurrence from the original anchor.
    // February 28 must not shift all subsequent runs of a job set for the 31st.
    fn occurrence(&self, index: i64) -> io::Result<Option<Zoned>> {
        let start: Zoned = self.start.parse().map_err(|_| invalid())?;
        if index == 0 {
            return Ok(Some(start));
        }
        let span = match self.repeat {
            Repeat::Once => return Ok(None),
            Repeat::Daily => Span::new().try_days(index),
            Repeat::Weekly => Span::new().try_weeks(index),
            Repeat::Monthly => Span::new().try_months(index),
        }
        .map_err(|_| invalid())?;
        start.checked_add(span).map(Some).map_err(|_| invalid())
    }

    /// Coalesce missed occurrences into one run.
    fn next_after(&self, instant: Timestamp) -> io::Result<Option<Zoned>> {
        let mut i = 0;
        while let Some(time) = self.occurrence(i)? {
            if time.timestamp() > instant {
                return Ok(Some(time));
            }
            i += 1;
            if i > 36600 {
                return Err(invalid());
            }
        }
        Ok(None)
    }
}

impl Job {
    fn validate(&self, job_path: &Path) -> io::Result<()> {
        if self.version != 1 {
            return Err(invalid());
        }
        let parent = std::path::absolute(job_path)?
            .parent()
            .ok_or_else(invalid)?
            .canonicalize()?;
        for path in [&self.left, &self.right] {
            address::validate(path)?;
            if !path.contains("://") {
                let root = Path::new(path);
                if !root.is_absolute() || parent.starts_with(root.canonicalize()?) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "save the job outside both sync roots",
                    ));
                }
            }
        }
        if let Some(schedule) = &self.schedule {
            schedule.occurrence(0)?;
        }
        Ok(())
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.validate(path)?;
        let mut file =
            NamedTempFile::new_in(std::path::absolute(path)?.parent().ok_or_else(invalid)?)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path)?;
        Ok(())
    }

    pub fn load(path: &Path) -> io::Result<(Self, File)> {
        if path.is_symlink() {
            return Err(invalid());
        }
        let mut file = File::open(path)?;
        if !file.metadata()?.is_file() || file.metadata()?.len() > 1024 * 1024 {
            return Err(invalid());
        }
        file.try_lock()
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "job in use"))?;
        let job: Job = serde_json::from_reader(&mut file).map_err(|_| invalid())?;
        job.validate(path)?;
        Ok((job, file))
    }

    pub fn due(&self, path: &Path, now: Timestamp) -> io::Result<Option<Zoned>> {
        let schedule = self.schedule.as_ref().ok_or_else(invalid)?;
        let state = path.with_added_extension("state");
        if state.is_symlink() {
            return Err(invalid());
        }
        let next = match File::open(state) {
            Ok(file) => {
                let saved: ResultState = serde_json::from_reader(file)?;
                let last = Timestamp::from_second(saved.last_run).map_err(|_| invalid())?;
                schedule.next_after(last)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => schedule.occurrence(0)?,
            Err(e) => return Err(e),
        };
        Ok(next.filter(|date| date.timestamp() <= now))
    }

    pub fn record(&self, path: &Path, now: Timestamp, completed: u64) -> io::Result<ResultState> {
        let schedule = self.schedule.as_ref().ok_or_else(invalid)?;
        let state = ResultState {
            completed_at: Timestamp::now().as_second(),
            last_run: now.as_second(),
            completed,
            next: schedule.next_after(now)?.map(|date| date.to_string()),
        };
        let mut file =
            NamedTempFile::new_in(std::path::absolute(path)?.parent().ok_or_else(invalid)?)?;
        serde_json::to_writer(&mut file, &state)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(path.with_added_extension("state"))?;
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn month_end_and_spring_time_transition_keep_the_original_anchor() {
        let monthly = Schedule {
            start: "2024-01-31T12:00[UTC]".into(),
            repeat: Repeat::Monthly,
        };
        assert_eq!(monthly.occurrence(1).unwrap().unwrap().day(), 29);
        assert_eq!(monthly.occurrence(2).unwrap().unwrap().day(), 31);
        let daily = Schedule {
            start: "2026-03-07T10:00[America/New_York]".into(),
            repeat: Repeat::Daily,
        };
        let first = daily.occurrence(0).unwrap().unwrap();
        let second = daily.occurrence(1).unwrap().unwrap();
        assert_eq!(second.hour(), 10);
        assert_eq!(
            second.timestamp().as_second() - first.timestamp().as_second(),
            23 * 3600
        );
    }
}
