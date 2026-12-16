//! An explicit, versioned preferences file. Profile directories also contain
//! credentials, workspaces and executable associations and are never copied.
use super::*;
use crate::plugin_settings::State;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::Path;

const FORMAT: &str = "itinavis-preferences-v1";
const MAX_SIZE: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format: String,
    preferences: Settings,
    installed: BTreeSet<String>,
    plugins: State,
}

impl Backup {
    fn new(mut preferences: Settings, plugins: State) -> Self {
        preferences.imported = Default::default();
        preferences.startup_profile = None;
        preferences.viewers.external = false;
        Self {
            format: FORMAT.into(),
            preferences,
            installed: itinavis_plugins::registry()
                .entries()
                .iter()
                .filter(|entry| entry.configurable())
                .map(|entry| entry.id.clone())
                .collect(),
            plugins,
        }
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let data = serde_json::to_vec_pretty(self)?;
        if data.len() as u64 > MAX_SIZE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        itinavis_config::write_config(path, &data)
    }

    fn load(path: &Path) -> io::Result<Self> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_SIZE + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_SIZE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let data: Self = serde_json::from_slice(&bytes)?;
        if data.format != FORMAT {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(data)
    }

    fn adapt(&mut self, here: &Settings) {
        let s = &mut self.preferences;
        s.imported.clone_from(&here.imported);
        s.startup_profile = here.startup_profile;
        s.viewers.external = here.viewers.external;
        s.read_error.clone_from(&here.read_error);
        if s.startup_folders
            .paths
            .iter()
            .any(|p| !p.as_os_str().is_empty() && !p.is_absolute())
        {
            s.startup_folders.clone_from(&here.startup_folders);
        }
    }
}

impl Preferences {
    pub(super) fn portability(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .gap_1()
            .child(
                Button::new("settings-export")
                    .small()
                    .ghost()
                    .disabled(!self.plugins.ready())
                    .label(label("pref_export"))
                    .tooltip(label("pref_export_hint"))
                    .on_click(cx.listener(|form, _, win, cx| form.export_file(win, cx))),
            )
            .child(
                Button::new("settings-import")
                    .small()
                    .ghost()
                    .disabled(!self.plugins.ready())
                    .label(label("pref_import"))
                    .tooltip(label("pref_import_hint"))
                    .on_click(cx.listener(|form, _, win, cx| form.import_file(win, cx))),
            )
    }

    pub(super) fn collect_patterns(&mut self, cx: &App) {
        for rule in &mut self.draft.viewers.formats {
            if let Some(input) = self.patterns.get(rule.kind.name()) {
                rule.patterns = input.read(cx).value().trim().to_owned();
            }
        }
    }

    fn finish_file(&mut self, result: Result<String, String>, cx: &mut Context<Self>) {
        match result {
            Ok(msg) => {
                self.error = None;
                self.transfer_notice = Some(msg);
            }
            Err(error) => {
                self.error = Some(error);
                self.transfer_notice = None;
            }
        }
        cx.notify();
    }

    fn export_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.save_startup_paths(cx) {
            return;
        }
        self.collect_patterns(cx);
        let plugins = match self.plugins.snapshot(cx) {
            Ok(p) => p,
            Err(e) => return self.finish_file(Err(e), cx),
        };
        let backup = Backup::new(self.draft.clone(), plugins);
        let dir = std::env::home_dir().unwrap_or_default();
        let picker = cx.prompt_for_new_path(&dir, Some("itinavis-settings.json"));
        cx.spawn_in(win, async move |owner, cx| {
            let result = match picker.await {
                Ok(Ok(Some(path))) => {
                    let write = cx.background_spawn(async move { backup.write(&path) });
                    write
                        .await
                        .map(|_| label("pref_exported"))
                        .map_err(|e| e.to_string())
                }
                Ok(Ok(None)) => return,
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => return,
            };
            let _ = owner.update(cx, |s, cx| s.finish_file(result, cx));
        })
        .detach();
    }

    fn import_file(&self, win: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("pref_import").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = match picker.await {
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    cx.background_spawn(async move { Backup::load(&path) })
                        .await
                        .map_err(|e| format!("{} · {e}", label("pref_import_error")))
                }
                Ok(Err(e)) => Err(e.to_string()),
                _ => return,
            };
            let _ = owner.update_in(cx, |s, win, cx| {
                let message = result.and_then(|data| s.stage_backup(data, win, cx));
                s.finish_file(message, cx);
            });
        })
        .detach();
    }

    fn stage_backup(
        &mut self,
        mut data: Backup,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        data.adapt(&self.draft);
        let skipped = self
            .plugins
            .import(data.plugins, &data.installed, win, cx)?;
        self.draft = data.preferences;
        self.preview(win, cx);
        self.patterns = self
            .draft
            .viewers
            .formats
            .iter()
            .map(|rule| {
                (
                    rule.kind.name(),
                    cx.new(|cx| InputState::new(win, cx).default_value(rule.patterns.clone())),
                )
            })
            .collect();
        for (field, path) in self
            .startup_paths
            .iter()
            .zip(&self.draft.startup_folders.paths)
        {
            field.update(cx, |f, cx| {
                f.set_value(path.to_string_lossy().into_owned(), win, cx)
            });
        }
        self.reset_layout = false;
        self.update_session = false;
        self.current = false;
        let mut message = label("pref_imported");
        if skipped > 0 {
            message.push_str(&format!(" {} {skipped}", label("pref_skipped")));
        }
        Ok(message)
    }
}
