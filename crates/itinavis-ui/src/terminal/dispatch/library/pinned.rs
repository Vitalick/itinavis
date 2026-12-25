//! Toolbar shortcuts refer to saved names. Command bodies live only in the library.
use super::*;
use std::path::Path;

impl Library {
    pub(super) fn load_pinned(path: &Path) -> Vec<String> {
        let path = path.with_extension("pinned.json");
        let mut names: Vec<String> = settings::read_json(&path).unwrap_or_default();
        let mut seen = BTreeSet::new();
        names.retain(|name| seen.insert(name.clone()) && store::valid(name, "x"));
        names
    }

    pub(super) fn is_pinned(&self, name: &str) -> bool {
        self.pinned.iter().any(|n| n == name)
    }

    pub(super) fn toggle_pinned(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.busy || !self.saved.contains_key(name) {
            return;
        }
        let mut names = self.pinned.clone();
        if self.is_pinned(name) {
            names.retain(|n| n != name);
        } else {
            names.push(name.to_owned());
        }
        self.save_pinned(names, cx);
    }

    pub(super) fn unpin_deleted(&mut self, cx: &mut Context<Self>) {
        let mut names = self.pinned.clone();
        names.retain(|name| self.saved.contains_key(name));
        if names != self.pinned {
            self.save_pinned(names, cx);
        }
    }

    fn save_pinned(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if settings::write_json(&path.with_extension("pinned.json"), &names).is_err() {
            self.status = Some("snippet.error");
            cx.notify();
            return;
        }
        self.pinned = names;
        self.status = None;
        let others: Vec<_> = Workspace::workspaces(cx)
            .filter_map(|w| w.read(cx).command_library.clone())
            .filter(|view| view.entity_id() != cx.entity_id())
            .collect();
        for other in others {
            other.update(cx, |s, cx| {
                if s.path.as_ref() == Some(&path) {
                    s.pinned.clone_from(&self.pinned);
                    s.notify_toolbar(cx);
                    cx.notify();
                }
            });
        }
        self.notify_toolbar(cx);
        cx.notify();
    }

    pub(super) fn notify_toolbar(&self, cx: &mut Context<Self>) {
        if let Some(owner) = self.owner.upgrade() {
            App::notify(cx, owner.entity_id());
        }
    }
}

impl Workspace {
    pub(crate) fn pinned_commands(&self, cx: &App) -> Vec<String> {
        let Some(view) = &self.command_library else {
            return Vec::new();
        };
        let s = view.read(cx);
        s.pinned
            .iter()
            .filter(|n| s.saved.contains_key(*n))
            .cloned()
            .collect()
    }

    pub(crate) fn run_pinned_command(
        &mut self,
        name: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.command_library.clone() else {
            return;
        };
        let library = view.read(cx);
        if library.busy || !library.is_pinned(name) {
            return;
        }
        let Some(command) = library.saved.get(name) else {
            return;
        };
        if command.body().contains(PARAMETER) {
            self.expanded = false;
            self.server_view.commands_visible = true;
            view.update(cx, |s, cx| {
                // Values supplied on a previous run are never reused by a shortcut.
                s.back_to_list(cx);
                s.filter.update(cx, |f, cx| f.set_value("", win, cx));
                s.choose(
                    CommandKey {
                        name: name.to_owned(),
                        imported: false,
                    },
                    win,
                    cx,
                );
                win.focus(&s.variable.focus_handle(cx), cx);
            });
        } else if let Err(message) =
            self.run_saved_command(name, command.body().to_owned(), win, cx)
        {
            self.notice = Some(label(message));
        }
        cx.notify();
    }
}
