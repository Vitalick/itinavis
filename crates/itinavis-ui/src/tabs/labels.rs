//! Tab labels are presentation only. Never use them to identify a transport.
use super::*;

fn with_folder(name: &str, path: &std::path::Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    format!("{name} · {}", if path.is_empty() { "/" } else { &path })
}

pub(super) fn resume_name(restore: &Resume, title: Option<&str>) -> String {
    let name = title.map_or_else(|| restore.caption(), str::to_owned);
    if let Resume::Server {
        files: true,
        terminal: false,
        folder: Some(path),
        ..
    } = restore
    {
        return with_folder(&name, path);
    }
    name
}

impl FileSlot {
    pub(crate) fn connection_label(&self) -> Option<String> {
        let session = self.session.as_ref()?;
        let base = self.title.as_deref().unwrap_or(&session.name);
        Some(numbered(base, self.connection_number))
    }

    pub(super) fn connected_caption(&self, cx: &App) -> String {
        let mut name = self.connection_label().expect("connected tab");
        if !self.terminal_tab {
            name = with_folder(&name, self.pane.read(cx).displayed_path());
        }
        name
    }
}

fn numbered(base: &str, number: usize) -> String {
    if number <= 1 {
        base.to_owned()
    } else {
        format!("{base} {number:02}")
    }
}

impl Workspace {
    /// Reserve a number at attachment, not at render time. Closing or dragging
    /// another tab must not silently change the label of a remaining session.
    pub(crate) fn number_connection_tab(&mut self, id: TabId) {
        let slot = &self.files[&id];
        let Some(live) = &slot.session else { return };
        let base = slot.title.as_deref().unwrap_or(&live.name);
        let occupied = self
            .files
            .iter()
            .filter(|(other, tab)| **other != id && tab.terminal_tab == slot.terminal_tab)
            .filter_map(|(_, tab)| tab.connection_label())
            .collect::<std::collections::BTreeSet<_>>();
        let mut number = slot.connection_number.max(1);
        if occupied.contains(&numbered(base, number)) {
            number = 1;
            while occupied.contains(&numbered(base, number)) {
                number += 1;
            }
        }
        self.files.get_mut(&id).unwrap().connection_number = number;
    }

    pub(crate) fn tab_hint(
        id: TabId,
        cx: &Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
        let owner = cx.weak_entity();
        move |win, cx| {
            // Directory reports can arrive without re-rendering the tab strip.
            let full = owner
                .upgrade()
                .map(|w| w.read(cx).tab_hint_text(id, cx))
                .unwrap_or_default();
            gpui_kit::component::tooltip::Tooltip::new(full).build(win, cx)
        }
    }

    pub(crate) fn tab_tooltip(&self, id: TabId, cx: &App) -> String {
        let Some(slot) = self.files.get(&id) else {
            return String::new();
        };
        if let Some(attempt) = &slot.attempt {
            return attempt.read(cx).tab_tooltip();
        }
        if let Some(summary) = slot.pane.read(cx).activity_summary(cx) {
            return format!("{}\n{summary}", self.display_name(id, cx));
        }
        let mut lines = vec![match &slot.resume {
            Some(restore) => slot.title.clone().unwrap_or_else(|| restore.caption()),
            None if !slot.terminal_tab => slot
                .connection_label()
                .unwrap_or_else(|| self.display_name(id, cx)),
            None => self.display_name(id, cx),
        }];
        if let Some(marker) = slot.privilege_marker(cx) {
            lines[0] = format!("{marker} · {}", lines[0]);
        }
        if let Some(live) = &slot.session {
            if slot.title.is_some() && live.name != lines[0] {
                lines.push(live.name.clone());
            }
            if live.title != live.name {
                lines.push(live.title.clone());
            }
        }
        let path = if let Some(restore) = &slot.resume {
            if slot.title.is_some() && restore.caption() != lines[0] {
                lines.push(restore.caption());
            }
            match restore {
                Resume::Server {
                    folder: Some(path), ..
                }
                | Resume::Local {
                    folder: Some(path), ..
                }
                | Resume::AddonFiles { folder: path, .. }
                | Resume::AddonTerminal {
                    folder: Some(path), ..
                } => Some(path.display().to_string()),
                _ => None,
            }
        } else if slot.terminal_tab {
            // A terminal's pane is a placeholder rooted at "/". Only a fresh
            // report from its own shell can supply a working directory.
            slot.shell
                .as_ref()
                .and_then(|shell| shell.read(cx).reported_folder().ok().flatten())
                .map(|path| path.display().to_string())
        } else {
            let pane = slot.pane.read(cx);
            let folder = pane.folder();
            Some(if folder.source.virtual_directories() {
                folder.source.display_path(pane.displayed_path())
            } else {
                pane.displayed_path().display().to_string()
            })
        };
        if let Some(mut path) = path {
            if slot.session.is_some() || matches!(slot.resume, Some(Resume::Server { .. })) {
                path = path.replace('\\', "/");
            }
            if !path.is_empty() && path != lines[0] {
                lines.push(path);
            }
        }
        lines.join("\n")
    }
}
