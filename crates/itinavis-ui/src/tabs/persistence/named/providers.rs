//! Resolve a tab against this process's active providers. Saved IDs cannot
//! introduce executable paths, commands or substitute another plugin kind.
use super::*;
use itinavis_plugins::{Addon, registry};

#[cfg(test)]
mod tests;

fn identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Resume {
    pub(crate) fn refresh_profile(&mut self, names: &BTreeMap<u64, remote::ProfileLabel>) {
        let Self::Server {
            profile: Some(id),
            files,
            caption,
            plugin,
            ..
        } = self
        else {
            return;
        };
        *caption = names.get(id).cloned();
        if let Some(label) = caption {
            // Older layouts have only the catalogue ID. Remember the connector
            // separately so its absence remains explainable if the catalogue
            // itself is temporarily unavailable on the next launch.
            let id = match &label.storage_plugin {
                Some(id) if identifier(id) => id.as_str(),
                Some(_) => "storage",
                None if *files => Plugin::Sftp.id(),
                None => Plugin::Ssh.id(),
            };
            *plugin = Some(id.to_owned());
        }
    }

    fn addon_kind(&self) -> Option<(&str, &'static str)> {
        match self {
            Self::AddonFiles {
                plugin, archive, ..
            } => Some((
                plugin,
                if archive.is_some() {
                    "archive"
                } else {
                    "filesystem"
                },
            )),
            Self::AddonTerminal { plugin, .. } => Some((plugin, "terminal")),
            _ => None,
        }
    }

    pub(super) fn addon(&self) -> Option<&'static Addon> {
        let (id, kind) = self.addon_kind()?;
        registry()
            .addons()
            .iter()
            .find(|a| a.id == id && a.kind == kind && a.can_launch())
    }

    pub(crate) fn blocker(&self) -> Option<&str> {
        if let Some((id, _)) = self.addon_kind() {
            return self
                .addon()
                .is_none()
                .then_some(if identifier(id) { id } else { "plugin" });
        }
        self.server_blocker_with(enabled)
            .or_else(|| self.terminal_blocker())
    }

    pub(super) fn server_blocker_with(&self, has: impl Fn(Plugin) -> bool) -> Option<&str> {
        let Self::Server {
            plugin,
            terminal,
            files,
            folder,
            ..
        } = self
        else {
            return None;
        };
        let provider = match plugin.as_deref() {
            Some(id) => match Plugin::ALL.iter().copied().find(|p| p.id() == id) {
                Some(p) => p,
                None => return Some(if identifier(id) { id } else { "storage" }),
            },
            None if *files && (*terminal || folder.is_some()) => Plugin::Sftp,
            None if *terminal => Plugin::Ssh,
            // A legacy file-only profile without a catalogue or an SFTP
            // path can use any storage. Keep its missing-profile message.
            None => return None,
        };
        if *terminal && !has(Plugin::Terminal) {
            return Some(Plugin::Terminal.id());
        }
        if !has(provider) {
            return Some(provider.id());
        }
        if matches!(provider, Plugin::Ssh | Plugin::Sftp) {
            if !has(Plugin::Ssh) {
                return Some(Plugin::Ssh.id());
            }
            if *files && !has(Plugin::Sftp) {
                return Some(Plugin::Sftp.id());
            }
        }
        None
    }
}

impl Workspace {
    pub(super) fn resume_addon(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(resume) = slot.resume.as_ref() else {
            return;
        };
        let Some(addon) = resume.addon() else { return };
        if self.active != id || slot.resume_state.get().is_some() {
            return;
        }
        match resume {
            Resume::AddonTerminal { .. } => self.launch_addon(addon, true, win, cx),
            Resume::AddonFiles {
                archive, folder, ..
            } => {
                let folder =
                    match itinavis_files::addon::reopen(addon.clone(), archive.clone(), folder) {
                        Ok(folder) => folder,
                        Err(error) => {
                            self.notice = Some(format!(
                                "{} · {} · {error}",
                                label("plugins.addon_error"),
                                addon.name(self.settings.language)
                            ));
                            cx.notify();
                            return;
                        }
                    };
                let pane = slot.pane.read(cx);
                let columns = pane.columns().clone();
                let navigation = pane.navigation();
                let locked = pane.path_locked();
                let (title, pinned) = (slot.title.clone(), slot.pinned);
                let view = self.files.get_mut(&id).unwrap().resume_view.take();
                self.add_files(id, folder, win, cx);
                let slot = self.files.get_mut(&id).unwrap();
                slot.title = title;
                slot.pinned = pinned;
                slot.pane.update(cx, |pane, cx| {
                    pane.set_columns(columns, cx);
                    pane.set_navigation(navigation, cx);
                    if let Some(view) = view {
                        if !view.filter.is_empty() {
                            pane.set_filter_with_mode(&view.filter, view.filter_mode, cx);
                        }
                        pane.restore_position(view.position, cx);
                    }
                    pane.set_path_locked(locked, cx);
                });
                cx.notify();
            }
            _ => {}
        }
    }
}
