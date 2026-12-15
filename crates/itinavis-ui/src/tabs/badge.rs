//! A tab's protocol follows its bound transport, independent of its title or alias.
use super::*;
use itinavis_files_ui::ListingStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TabState {
    Local,
    Running,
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
            ("LOCAL", false) => label("tab_local_files"),
            ("LOCAL", true) => label("tab_local_terminal"),
            ("SSH+SFTP", _) => format!("{} · SSH + SFTP", label("server_both")),
            ("TELNET/S", _) => format!("{} · Telnet/TLS", label("server_terminal")),
            ("REMOTE", _) => label("server_files"),
            (tag, true) => format!("{} · {tag}", label("server_terminal")),
            (tag, false) => format!("{} · {tag}", label("server_files")),
        };
        let status = match self.state {
            TabState::Local => return kind,
            TabState::Running => "tab_process_running",
            TabState::Offline => "snapshot_offline",
            TabState::Connecting => "connecting",
            TabState::Waiting => "ssh_needs_reply",
            TabState::Connected => "ssh_ready",
            TabState::Loading => "tab_loading_folder",
            TabState::Listed => "tab_folder_loaded",
            TabState::ListingFailed => "tab_folder_failed",
            TabState::Failed => "tab_connection_failed",
            TabState::Disconnected => "tab_connection_lost",
            TabState::Ended => "disconnected",
        };
        format!("{kind} · {}", label(status))
    }

    pub(crate) fn view(self, id: TabId, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let ink = match self.state {
            TabState::Local | TabState::Running | TabState::Offline => theme.muted_foreground,
            TabState::Connected | TabState::Listed => theme.success,
            TabState::Connecting | TabState::Waiting | TabState::Loading => theme.warning,
            TabState::Failed
            | TabState::ListingFailed
            | TabState::Disconnected
            | TabState::Ended => theme.danger,
        };
        div()
            .id(("tab-status", id))
            .test_support()
            .flex_none()
            .rounded(px(4.))
            .px_1()
            .text_size(rems(0.625))
            .line_height(rems(1.))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(ink.opacity(if theme.is_dark() { 0.13 } else { 0.09 }))
            .text_color(ink)
            .child(self.tag)
    }
}

impl FileSlot {
    pub(crate) fn tab_badge(&self, cx: &App) -> Option<TabBadge> {
        if let Some(attempt) = &self.attempt {
            return Some(attempt.read(cx).tab_badge());
        }
        if let Some(resume) = &self.resume {
            let state = TabState::Offline;
            return match resume {
                Resume::Server {
                    files,
                    terminal,
                    caption,
                    ..
                } => {
                    // A missing catalog entry could have used any storage driver.
                    let storage = caption
                        .as_ref()
                        .map_or_else(|| (!*terminal).then_some("REMOTE"), |p| p.storage);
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
                Resume::Hidden => None,
            };
        }

        let terminal = self.terminal_tab;
        let shell = self.shell.as_ref().filter(|_| terminal).map(|s| s.read(cx));
        let ended = shell.is_some_and(|s| !s.running());
        if let Some(live) = &self.session {
            let storage = live.storage_protocol();
            let state = if live.disconnected() {
                TabState::Disconnected
            } else if ended {
                TabState::Ended
            } else if storage.is_some() {
                // Object stores and FTP open connections per request.
                match self.pane.read(cx).listing_status() {
                    ListingStatus::Pending => TabState::Loading,
                    ListingStatus::Ready => TabState::Listed,
                    ListingStatus::Failed => TabState::ListingFailed,
                }
            } else {
                TabState::Connected
            };
            return Some(TabBadge::server(storage, !terminal, terminal, state));
        }
        let stream = shell.and_then(Shell::stream_protocol);
        let state = if ended {
            TabState::Ended
        } else if stream.is_some() {
            TabState::Connected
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
        let details = self.tab_tooltip(id, cx);
        match self.files.get(&id).and_then(|slot| slot.tab_badge(cx)) {
            Some(badge) => format!("{}\n{details}", badge.description()),
            None => details,
        }
    }
}
