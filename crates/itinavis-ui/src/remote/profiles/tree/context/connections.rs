use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Launch {
    Tabs,
    Sftp,
    Files,
    Both,
    Folder,
    Window,
    Group,
}

impl Launch {
    pub(super) fn mode(self, profile: &Profile, data: &Catalog) -> Option<Mode> {
        if profile.unavailable() {
            return None;
        }
        if profile.storage.is_some() {
            return matches!(
                self,
                Self::Window | Self::Group | Self::Folder | Self::Files
            )
            .then_some(Mode::Files);
        }
        let requested = match self {
            Self::Tabs => Mode::Terminal,
            Self::Sftp | Self::Files => Mode::Files,
            Self::Both => return SshChannels::current().both().then_some(Mode::Both),
            Self::Window | Self::Group | Self::Folder => profile.list_action(&data.defaults),
        };
        SshChannels::current().resolve(Some(requested))
    }
}

impl Manager {
    pub(super) fn action_profiles<'a>(
        &self,
        group: Option<&str>,
        store: &'a Store,
    ) -> Vec<&'a Profile> {
        let mut rows = Vec::new();
        self.branches("", 0, "", true, &mut rows, store);
        rows.into_iter()
            .filter_map(|row| match row {
                Row::Server(profile, _)
                    if group.map_or_else(
                        || {
                            store.checked.contains(&profile.id)
                                || store.checked.is_empty() && store.cursor == Some(profile.id)
                        },
                        |path| group_contains(path, &profile.group),
                    ) =>
                {
                    Some(profile)
                }
                _ => None,
            })
            .collect()
    }

    fn context_requests(
        &self,
        launch: Launch,
        group: Option<&str>,
        anchor: tabs::TabId,
        store: &Store,
    ) -> Vec<Request> {
        let mut requests = Vec::new();
        for profile in self.action_profiles(group, store) {
            let Some(mode) = launch.mode(profile, &store.data) else {
                continue;
            };
            let mut request = Request::from_profile(profile, &store.data, anchor);
            request.prefs.mode = Some(mode);
            request.follow_previous = !requests.is_empty();
            request.target = if launch == Launch::Group && requests.is_empty() {
                Destination::Split(SplitAxis::Columns)
            } else {
                Destination::Tab
            };
            requests.push(request);
        }
        requests
    }

    pub(super) fn launch_selection(
        &mut self,
        launch: Launch,
        group: Option<&str>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let store = self.store.clone();
        if store.read(cx).busy {
            return;
        }
        let anchor = if self.sidebar {
            owner.read(cx).active
        } else {
            self.anchor
        };
        let requests = self.context_requests(launch, group, anchor, store.read(cx));
        if requests.is_empty() {
            return;
        }
        if !self.sidebar {
            win.close_dialog(cx);
        }
        if launch == Launch::Window {
            let folder = owner.read(cx).local.clone();
            let open = Workspace::open_native_window(folder, None, None, true, cx);
            cx.spawn_in(win, async move |manager, cx| match open.await {
                Ok((handle, destination)) => {
                    let _ = handle.update(cx, |_, win, cx| {
                        Self::queue_profiles(destination.downgrade(), store, requests, win, cx);
                    });
                }
                Err(error) => {
                    let _ = manager.update(cx, |m, cx| {
                        let _ = m.owner.update(cx, |w, cx| {
                            w.notice = Some(error.to_string());
                            cx.notify();
                        });
                    });
                }
            })
            .detach();
        } else {
            win.defer(cx, move |win, cx| {
                Self::queue_profiles(owner.downgrade(), store, requests, win, cx)
            });
        }
    }
}
