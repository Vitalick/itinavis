//! Plugin state in the shared preferences draft. Only activation changes
//! require a restart. The registry still describes the current process.
use super::*;
use itinavis_plugins::{
    Entry, Settings as Values, disabled, save_disabled, save_settings, settings,
};
use serde_json::Value;
use std::{collections::BTreeSet, io, path::Path};

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    excluded: BTreeSet<String>,
    values: Values,
}

impl State {
    fn read() -> io::Result<Self> {
        Ok(Self {
            excluded: disabled()?,
            values: settings()?,
        })
    }
}

#[derive(Clone)]
pub(crate) struct Draft {
    base: State,
    edited: State,
}

impl Draft {
    pub(crate) fn snapshot(&self) -> State {
        self.edited.clone()
    }

    // Merge known fields into the draft. A backup from a different machine
    // cannot add a plugin, disable the core, or erase local-only options.
    pub(crate) fn import(
        &mut self,
        data: State,
        installed: &BTreeSet<String>,
        entries: &[Entry],
    ) -> Result<usize, String> {
        let mut next = self.clone();
        let mut skipped = 0;
        for (id, fields) in data.values {
            let Some(entry) = entries.iter().find(|e| e.id == id) else {
                skipped += fields.len();
                continue;
            };
            for (key, value) in fields {
                let Some(field) = entry.settings().iter().find(|f| f.key == key) else {
                    skipped += 1;
                    continue;
                };
                if !field.accepts(&value) {
                    return Err(format!("{} · {id} / {key}", label("settings.error")));
                }
                next.set(&id, &key, value);
            }
        }
        for entry in entries.iter().filter(|e| installed.contains(&e.id)) {
            next.toggle(entry, !data.excluded.contains(&entry.id));
        }
        self.edited = next.edited;
        Ok(skipped)
    }

    pub(crate) fn read() -> io::Result<Self> {
        Ok(Self::new(State::read()?))
    }

    fn new(base: State) -> Self {
        Self {
            edited: base.clone(),
            base,
        }
    }

    pub(crate) fn checked(&self, entry: &Entry) -> bool {
        !self.edited.excluded.contains(&entry.id)
    }

    pub(crate) fn toggle(&mut self, entry: &Entry, load: bool) {
        if entry.configurable() {
            if load {
                self.edited.excluded.remove(&entry.id);
            } else {
                self.edited.excluded.insert(entry.id.clone());
            }
        }
    }

    pub(crate) fn value(&self, id: &str, key: &str) -> Option<&Value> {
        self.edited.values.get(id)?.get(key)
    }

    pub(crate) fn set(&mut self, id: &str, key: &str, value: Value) {
        self.edited
            .values
            .entry(id.into())
            .or_default()
            .insert(key.into(), value);
    }

    // Only apply changes made in this dialog. Other windows can edit
    // unrelated plugins, or even other fields of the same plugin.
    fn merge(&self, mut current: State) -> Result<State, String> {
        for id in self.edited.excluded.difference(&self.base.excluded) {
            current.excluded.insert(id.clone());
        }
        for id in self.base.excluded.difference(&self.edited.excluded) {
            current.excluded.remove(id);
        }
        for (id, fields) in &self.edited.values {
            for (key, value) in fields {
                let previous = self.base.values.get(id).and_then(|v| v.get(key));
                if previous == Some(value) {
                    continue;
                }
                let target = current.values.entry(id.clone()).or_default();
                if target.get(key) != previous && target.get(key) != Some(value) {
                    return Err(format!("{} · {id} / {key}", label("settings.stale")));
                }
                target.insert(key.clone(), value.clone());
            }
        }
        Ok(current)
    }

    // The app and plugins have separate files. If a later write fails,
    // undo the successful plugin writes before returning to the editor.
    pub(crate) fn save_with(
        &mut self,
        save_app: impl FnOnce() -> io::Result<()>,
    ) -> Result<(), String> {
        let app_error = |e| format!("{} · {e}", label("settings.error"));
        if self.base == self.edited {
            return save_app().map_err(app_error);
        }
        let plugin_error = |e| format!("{} · {e}", label("plugins.state.write_error"));
        let before = State::read().map_err(plugin_error)?;
        let after = self.merge(before.clone())?;
        let options_changed = before.values != after.values;
        let load_changed = before.excluded != after.excluded;
        if options_changed {
            save_settings(&after.values).map_err(plugin_error)?;
        }
        let mut load_saved = false;
        let result = if load_changed {
            save_disabled(&after.excluded)
                .map(|()| load_saved = true)
                .map_err(plugin_error)
        } else {
            Ok(())
        };
        if let Err(mut error) = result.and_then(|()| save_app().map_err(app_error)) {
            if load_saved && let Err(e) = save_disabled(&before.excluded) {
                error.push_str(&format!(" · {}", plugin_error(e)));
            }
            if options_changed && let Err(e) = save_settings(&before.values) {
                error.push_str(&format!(" · {}", plugin_error(e)));
            }
            return Err(error);
        }
        self.base.clone_from(&self.edited);
        Ok(())
    }
}

pub(crate) fn types(entry: &Entry) -> String {
    entry
        .kinds()
        .iter()
        // A missing library can only supply the filename prefix "multi".
        // Loaded modules always report their actual capabilities.
        .filter(|kind| kind.as_str() != "multi")
        .map(|kind| {
            label(match kind.as_str() {
                "filesystem" => "plugins.type.filesystem",
                "terminal" => "plugins.type.terminal",
                "interface" => "plugins.type.interface",
                "service" => "plugins.type.service",
                "viewer" => "plugins.type.viewer",
                "archive" => "plugins.type.archive",
                "content" => "plugins.type.content",
                _ => return kind.clone(),
            })
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(crate) fn status(entry: &Entry) -> String {
    let mut text = label(match entry.status {
        "ready" if !entry.configurable() => "plugins.type.essential",
        "ready" if entry.builtin => "plugins.type.builtin",
        "ready" => "plugins.state.loaded",
        "disabled" => "plugins.state.disabled",
        "dependency" => "plugins.state.blocked",
        "missing" => "plugins.state.missing",
        "incompatible" => "plugins.state.incompatible",
        _ => "plugins.state.invalid",
    });
    if !matches!(entry.status, "ready" | "disabled") {
        text.push_str(" · ");
        text.push_str(&entry.id);
    }
    if !entry.blocked_by.is_empty() {
        text.push_str(" · ");
        text.push_str(&entry.blocked_by.join(", "));
    }
    text
}

pub(crate) fn matches(entry: &Entry, lang: &str, query: &str) -> bool {
    let hit = |text: &str| text.to_lowercase().contains(query);
    query.is_empty()
        || hit(&entry.id)
        || hit(entry.name(lang))
        || hit(entry.description(lang))
        || entry
            .native_plugin()
            .is_some_and(|p| hit(&p.library_name()))
        || hit(&types(entry))
        || hit(&status(entry))
        || entry.requires.iter().chain(&entry.optional).any(|s| hit(s))
        || entry
            .settings()
            .iter()
            .any(|field| matches_field(field, lang, query))
}

pub(crate) fn matches_field(field: &itinavis_plugins::Setting, lang: &str, query: &str) -> bool {
    let hit = |text: &str| text.to_lowercase().contains(query);
    hit(&field.key)
        || hit(field.name(lang))
        || hit(field.description(lang))
        || field.choices.iter().any(|choice| hit(choice.name(lang)))
}

impl Workspace {
    pub(crate) fn addon_file_available(&self, cx: &App) -> bool {
        self.addon_file(cx).is_some()
    }

    fn addon_file<'a>(&'a self, cx: &'a App) -> Option<&'a Path> {
        let slot = self.files.get(&self.active)?;
        let pane = slot.pane.read(cx);
        if slot.terminal_tab
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || pane.folder().source.is_remote()
            || !pane.ready()
        {
            return None;
        }
        pane.selected_file_path()
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, Entry, State, Values, matches, status, types};
    use itinavis_plugins::registry;
    use serde_json::json;
    use std::{
        collections::{BTreeMap, BTreeSet},
        io,
    };

    fn sample(id: &str) -> Entry {
        registry()
            .entries()
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .clone()
    }

    #[test]
    fn portable_plugins_merge_checks_values_and_preserves_machine_only_modules() {
        let files = sample("files");
        let viewer = sample("viewer");
        let mut draft = Draft::new(State::default());
        draft.toggle(&viewer, false);
        let mut incoming = State::default();
        incoming.excluded.insert("files".into());
        incoming
            .values
            .entry("not-installed".into())
            .or_default()
            .insert("missing".into(), json!("old"));
        let entries = [files.clone(), viewer.clone()];
        assert_eq!(
            draft
                .import(incoming, &BTreeSet::from(["files".into()]), &entries)
                .unwrap(),
            1
        );
        assert!(draft.checked(&files));
        assert!(!draft.checked(&viewer));
        draft
            .import(
                State::default(),
                &BTreeSet::from(["viewer".into()]),
                &entries,
            )
            .unwrap();
        assert!(draft.checked(&viewer));
        if let Some(entry) = registry()
            .entries()
            .iter()
            .find(|e| !e.settings().is_empty())
        {
            let key = entry.settings()[0].key.clone();
            let mut invalid = State::default();
            invalid
                .values
                .entry(entry.id.clone())
                .or_default()
                .insert(key, json!(["invalid"]));
            let before = draft.snapshot();
            assert!(
                draft
                    .import(invalid, &BTreeSet::new(), registry().entries())
                    .is_err()
            );
            assert!(draft.snapshot() == before);
        }
    }

    #[test]
    fn plugin_draft_preserves_unrelated_changes_and_builtin_state() {
        let mut draft = Draft::new(State::default());
        let viewer = sample("viewer");
        draft.toggle(&sample("files"), false);
        draft.toggle(&viewer, false);
        draft.set("a", "preview", json!(false));
        let disk = State {
            excluded: BTreeSet::from(["old".to_owned()]),
            values: Values::from([("a".into(), BTreeMap::from([("mode".into(), json!("hex"))]))]),
        };
        let merged = draft.merge(disk.clone()).unwrap();
        assert_eq!(
            merged.excluded,
            BTreeSet::from(["old".into(), viewer.id.clone()])
        );
        assert_eq!(merged.values["a"]["mode"], "hex");
        assert_eq!(merged.values["a"]["preview"], false);
        draft.toggle(&viewer, true);
        assert!(draft.checked(&viewer));
        let mut changed = disk;
        changed
            .values
            .get_mut("a")
            .unwrap()
            .insert("preview".into(), json!(true));
        assert!(draft.merge(changed).is_err());
    }

    #[test]
    fn plugin_filter_includes_filename_metadata_dependencies_and_blocking_reason() {
        let mut entry = sample("json");
        entry.status = "dependency";
        entry.blocked_by = vec!["viewer".into()];
        assert!(matches(&entry, "ru", "viewer-json"));
        assert!(matches(&entry, "en", "viewer"));
        assert!(matches(&entry, "ru", &entry.name("ru").to_lowercase()));
        assert!(status(&entry).contains("viewer"));
        assert!(status(&entry).contains("json"));
        entry.status = "missing";
        entry.blocked_by.clear();
        assert!(status(&entry).contains("json"));
        assert!(!matches(&entry, "en", "no-such-plugin"));
    }

    #[test]
    fn multi_plugin_lists_each_capability_even_offline() {
        let entry = sample("analysis");
        let text = types(&entry);
        assert!(!text.contains("multi"));
        for key in [
            "plugins.type.viewer",
            "plugins.type.interface",
            "plugins.type.content",
        ] {
            assert!(text.contains(&itinavis::label(key)), "{text} omits {key}");
        }
    }

    #[test]
    fn unchanged_draft_does_not_need_plugin_storage() {
        let mut draft = Draft::new(State::default());
        draft.save_with(|| Ok(())).unwrap();
        assert!(draft.save_with(|| Err(io::Error::other("failed"))).is_err());
    }
}
