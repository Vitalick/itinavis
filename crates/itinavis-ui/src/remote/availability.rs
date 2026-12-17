//! Resolve active connectors for this process without rewriting the catalogue.
use super::{Mode, Plugin, Request, Storage, catalog::Profile, enabled};

#[derive(Clone, Copy)]
pub(super) struct SshChannels {
    pub terminal: bool,
    pub files: bool,
}

impl SshChannels {
    pub fn current() -> Self {
        Self {
            terminal: super::ssh_terminal_available(enabled),
            files: enabled(Plugin::Sftp),
        }
    }

    pub fn any(self) -> bool {
        self.terminal || self.files
    }

    pub fn both(self) -> bool {
        self.terminal && self.files
    }

    /// An implicit default and a pair can use the remaining channel. Never
    /// turn an explicit SSH request into an SFTP connection or vice versa.
    pub fn resolve(self, requested: Option<Mode>) -> Option<Mode> {
        match requested {
            Some(Mode::Both) if self.both() => Some(Mode::Both),
            Some(Mode::Files) => self.files.then_some(Mode::Files),
            Some(Mode::Terminal) => self.terminal.then_some(Mode::Terminal),
            _ if self.terminal => Some(Mode::Terminal),
            _ => self.files.then_some(Mode::Files),
        }
    }
}

impl Storage {
    pub(super) fn plugin(&self) -> Option<Plugin> {
        Some(match self {
            Self::S3 { .. } => Plugin::S3,
            Self::Rclone { .. } => Plugin::Rclone,
            Self::Web {
                collection: true, ..
            } => Plugin::WebDav,
            Self::Web { .. } => Plugin::Http,
            Self::Ftp { .. } => Plugin::Ftp,
            Self::Unavailable(_) => return None,
        })
    }

    pub(super) fn disabled_reason(&self) -> Option<&'static str> {
        match self.plugin() {
            None => Some("storage.unknown"),
            Some(plugin) if !enabled(plugin) => Some("plugins.unavailable"),
            Some(_) => None,
        }
    }
}

impl Profile {
    pub(super) fn disabled_reason(&self) -> Option<&'static str> {
        match &self.storage {
            Some(storage) => storage.disabled_reason(),
            None => (!SshChannels::current().any()).then_some("plugins.unavailable"),
        }
    }
}

impl Request {
    pub(super) fn prepare_plugins(&mut self) -> Result<(), &'static str> {
        if let Some(storage) = &self.storage {
            if let Some(key) = storage.disabled_reason() {
                return Err(key);
            }
        } else {
            let mode = SshChannels::current()
                .resolve(self.prefs.mode)
                .ok_or("plugins.unavailable")?;
            self.prefs.mode = Some(mode);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_channel_only_falls_back_for_implicit_or_paired_requests() {
        for terminal in [false, true] {
            for files in [false, true] {
                let channels = SshChannels { terminal, files };
                let expected = match (terminal, files) {
                    (true, true) => Some(Mode::Both),
                    (false, true) => Some(Mode::Files),
                    (true, false) => Some(Mode::Terminal),
                    _ => None,
                };
                assert_eq!(channels.resolve(Some(Mode::Both)), expected);
                assert_eq!(
                    channels.resolve(Some(Mode::Terminal)),
                    terminal.then_some(Mode::Terminal)
                );
                assert_eq!(
                    channels.resolve(Some(Mode::Files)),
                    files.then_some(Mode::Files)
                );
                assert_eq!(
                    channels.resolve(None),
                    if terminal {
                        Some(Mode::Terminal)
                    } else {
                        expected
                    }
                );
            }
        }
    }

    #[test]
    fn web_resources_and_collections_have_independent_plugins() {
        for (collection, expected) in [(true, Plugin::WebDav), (false, Plugin::Http)] {
            let storage = Storage::Web {
                url: "https://example.invalid/path".into(),
                user: String::new(),
                collection,
                read_only: true,
            };
            assert_eq!(storage.plugin(), Some(expected));
            assert_eq!(storage.disabled_reason().is_none(), enabled(expected));
        }
    }
}
