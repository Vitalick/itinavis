//! A tab's protocol follows its bound transport, independent of its title or alias.
use super::*;
use itinavis_files_ui::ListingStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TabState {
    Local,
    Running,
    Unread,
    Offline,
    Connecting,
    Waiting,
    Connected,
    Loading,
    Listed,
    ListingFailed,
    Failed,
    Disconnected,
    Ended,
}

impl TabState {
    fn listing(pane: &FilePane) -> Self {
        if pane.is_computer() {
            return Self::Local;
        }
        match pane.listing_status() {
            ListingStatus::Pending => Self::Loading,
            ListingStatus::Ready => Self::Listed,
            ListingStatus::Failed => Self::ListingFailed,
        }
    }

    fn colors(self, cx: &App) -> (Hsla, Hsla) {
        let theme = cx.theme();
        let ink = match self {
            Self::Local | Self::Running | Self::Connected | Self::Listed => theme.success,
            Self::Unread => Hsla::from(rgb(if theme.is_dark() { 0x72b5ff } else { 0x1664b5 })),
            Self::Connecting | Self::Waiting | Self::Loading => {
                // Use a yellow fill with dark lettering on light surfaces.
                return (
                    theme.warning,
                    Hsla::from(rgb(0xffcb32)).opacity(if theme.is_dark() { 0.15 } else { 0.26 }),
                );
            }
            Self::Offline
            | Self::Failed
            | Self::ListingFailed
            | Self::Disconnected
            | Self::Ended => theme.danger,
        };
        (ink, ink.opacity(if theme.is_dark() { 0.13 } else { 0.09 }))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TabBadge {
    pub(super) tag: &'static str,
    pub(super) terminal: bool,
    pub(super) state: TabState,
}

impl TabBadge {
    pub(crate) fn server(
        storage: Option<&'static str>,
        files: bool,
        terminal: bool,
        state: TabState,
    ) -> Self {
        let tag = storage.unwrap_or(match (files, terminal) {
            (true, true) => "SSH+SFTP",
            (_, true) => "SSH",
            _ => "SFTP",
        });
        Self {
            tag,
            terminal: terminal && storage.is_none(),
            state,
        }
    }

    pub(super) fn description(self) -> String {
        let kind = match (self.tag, self.terminal) {
            (tag @ ("ZIP" | "TAR" | "TGZ"), false) => {
                format!("{} · {tag}", label("plugins.type.archive"))
            }
            ("LOCAL", false) => label("tabs.local_files"),
            ("LOCAL", true) => label("tabs.local_terminal"),
            ("SSH+SFTP", _) => format!("{} · SSH + SFTP", label("server.layout.both")),
            ("TELNET/S", _) => format!("{} · Telnet/TLS", label("server.layout.terminal")),
            ("REMOTE", _) => label("server.layout.files"),
            (tag, true) => format!("{} · {tag}", label("server.layout.terminal")),
            (tag, false) => format!("{} · {tag}", label("server.layout.files")),
        };
        let status = match self.state {
            TabState::Local => return kind,
            TabState::Unread => "tabs.status.unread",
            TabState::Running => "tabs.status.process_running",
            TabState::Offline => "snapshot.offline",
            TabState::Connecting => "ssh.connecting",
            TabState::Waiting => "ssh.prompt.needs_reply",
            TabState::Connected => "ssh.status.ready",
            TabState::Loading => "tabs.status.loading_folder",
            TabState::Listed => "tabs.status.folder_loaded",
            TabState::ListingFailed => "tabs.status.folder_failed",
            TabState::Failed => "tabs.status.connection_failed",
            TabState::Disconnected => "tabs.status.connection_lost",
            TabState::Ended => "terminal.disconnected",
        };
        format!("{kind} · {}", label(status))
    }

    pub(crate) fn view(self, id: TabId, cx: &App) -> impl IntoElement + use<> {
        self.strip_badge(id, false, cx)
    }

    pub(super) fn strip_badge(
        self,
        id: TabId,
        compact: bool,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let (ink, background) = if self.terminal
            && matches!(
                self.state,
                TabState::Local | TabState::Running | TabState::Connected
            ) {
            let ink = cx.theme().muted_foreground;
            (ink, ink.opacity(0.1))
        } else {
            self.state.colors(cx)
        };
        div()
            .id(("tab-status", id))
            .test_support()
            .flex_none()
            .when(compact, |d| d.size_2().rounded_full().bg(ink))
            .when(!compact, |d| {
                d.rounded(px(4.))
                    .px_1()
                    .text_size(rems(0.625))
                    .line_height(rems(1.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(background)
                    .text_color(ink)
                    .child(self.tag)
            })
    }
}

impl FileSlot {
    pub(crate) fn set_resume_state(&self, state: Option<TabState>, cx: &mut Context<Workspace>) {
        if (self.resume.is_some() || self.session.is_some() || self.terminal_tab)
            && self.resume_state.replace(state) != state
        {
            cx.notify();
        }
    }

    pub(crate) fn connection_lost(&self, cx: &App) -> bool {
        self.attempt.is_none()
            && self.resume.is_none()
            && (self.session.as_ref().is_some_and(|s| s.disconnected())
                || (self.terminal_tab
                    && self.shell.as_ref().is_some_and(|s| !s.read(cx).running())))
    }

    pub(crate) fn tab_badge(&self, cx: &App) -> Option<TabBadge> {
        if self.pane.read(cx).is_activity() {
            return None;
        }
        if let Some(attempt) = &self.attempt {
            return Some(attempt.read(cx).tab_badge());
        }
        if let Some(resume) = &self.resume {
            let state = self.resume_state.get().unwrap_or(TabState::Offline);
            return match resume {
                Resume::Server {
                    files,
                    terminal,
                    caption,
                    plugin,
                    ..
                } => {
                    let storage = caption.as_ref().map_or_else(
                        || match plugin.as_deref() {
                            Some("sftp" | "ssh") => None,
                            Some("ftp") => Some("FTP"),
                            Some("s3") => Some("S3"),
                            Some("webdav") => Some("WebDAV"),
                            Some("http") => Some("HTTP"),
                            Some("rclone") => Some("RCLONE"),
                            _ => (!*terminal).then_some("REMOTE"),
                        },
                        |p| p.storage,
                    );
                    Some(TabBadge::server(storage, *files, *terminal, state))
                }
                Resume::Local { .. } => Some(TabBadge {
                    tag: "LOCAL",
                    terminal: true,
                    state,
                }),
                Resume::Stream { protocol, .. } => Some(TabBadge {
                    tag: Shell::stream_tag(protocol),
                    terminal: true,
                    state,
                }),
                Resume::AddonFiles { .. } | Resume::AddonTerminal { .. } => Some(TabBadge {
                    tag: "PLUGIN",
                    terminal: matches!(resume, Resume::AddonTerminal { .. }),
                    state,
                }),
                Resume::Hidden => None,
            };
        }

        let terminal = self.terminal_tab;
        if !terminal && let Some(tag) = itinavis_files_ui::archive::tag(self.pane.read(cx).folder())
        {
            return Some(TabBadge {
                tag,
                terminal,
                state: TabState::listing(self.pane.read(cx)),
            });
        }
        let shell = self.shell.as_ref().filter(|_| terminal).map(|s| s.read(cx));
        let ended = shell.is_some_and(|s| !s.running());
        let unread = shell.is_some_and(|s| s.unread);
        if let Some(live) = &self.session {
            let storage = live.storage_protocol();
            let state = if let Some(pending) = self.resume_state.get() {
                pending
            } else if live.disconnected() {
                TabState::Disconnected
            } else if ended {
                TabState::Ended
            } else if unread {
                TabState::Unread
            } else if storage.is_some() {
                // Object stores and FTP open connections per request.
                TabState::listing(self.pane.read(cx))
            } else {
                TabState::Connected
            };
            return Some(TabBadge::server(storage, !terminal, terminal, state));
        }
        let stream = shell.and_then(Shell::stream_protocol);
        let state = if let Some(pending) = self.resume_state.get() {
            pending
        } else if ended {
            TabState::Ended
        } else if unread {
            TabState::Unread
        } else if stream.is_some() {
            TabState::Connected
        } else if terminal && shell.is_none() {
            TabState::Offline
        } else if terminal {
            TabState::Running
        } else {
            TabState::Local
        };
        Some(TabBadge {
            tag: stream.unwrap_or("LOCAL"),
            terminal,
            state,
        })
    }
}

impl Workspace {
    pub(crate) fn tab_hint_text(&self, id: TabId, cx: &App) -> String {
        let mut details = self.tab_tooltip(id, cx);
        if let Some(plugin) = self
            .files
            .get(&id)
            .and_then(|slot| slot.resume.as_ref())
            .and_then(Resume::blocker)
        {
            details.push_str(&format!("\n{} {plugin}", label("snapshot.plugin_required")));
        }
        match self.files.get(&id).and_then(|slot| slot.tab_badge(cx)) {
            Some(badge) => format!("{}\n{details}", badge.description()),
            None => details,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TabState;
    use gpui_kit::{TestAppContext, component::ActiveTheme};

    #[gpui_kit::test]
    fn status_colors_are_consistent_across_transports(cx: &mut TestAppContext) {
        use TabState::*;
        cx.update(|cx| {
            gpui_kit::init(cx);
            let theme = cx.theme();
            for state in [Offline, Failed, ListingFailed, Disconnected, Ended] {
                assert_eq!(state.colors(cx).0, theme.danger, "{state:?}");
            }
            assert!(Unread.colors(cx).0 != theme.danger && Unread.colors(cx).0 != theme.success);
            for state in [Connecting, Waiting, Loading] {
                assert_eq!(state.colors(cx).0, theme.warning, "{state:?}");
            }
            for state in [Local, Running, Connected, Listed] {
                assert_eq!(state.colors(cx).0, theme.success, "{state:?}");
            }
        });
    }
}
