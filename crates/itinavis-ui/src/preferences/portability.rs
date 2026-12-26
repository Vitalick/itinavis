//! Explicit transfer of selected settings. Credentials stay in the local vault.
//! Managed identities can travel separately, still sealed with their own passwords.
mod backup;
mod chooser;

use super::*;
use crate::plugin_settings::State;
use backup::Backup;
use chooser::Part;
use std::collections::BTreeSet;
use std::io;

pub(crate) fn write_server_backup(
    servers: remote::ServerBackup,
    path: &std::path::Path,
) -> io::Result<()> {
    Backup::servers(servers).write(path)
}

#[derive(Default)]
pub(super) struct Pending {
    pub(super) servers: Option<remote::ServerImport>,
    pub(super) keys: Option<remote::KeyImport>,
}

impl Pending {
    pub(super) fn save_with(&mut self, save: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let save_servers = || match &mut self.servers {
            Some(servers) => servers.save_with(save),
            None => save(),
        };
        match &self.keys {
            Some(keys) => keys.save_with(save_servers),
            None => save_servers(),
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
                    .label(label("settings.backup.export"))
                    .tooltip(label("settings.backup.export_hint"))
                    .on_click(cx.listener(|form, _, win, cx| form.choose_parts(None, win, cx))),
            )
            .child(
                Button::new("settings-import")
                    .small()
                    .ghost()
                    .label(label("settings.backup.import"))
                    .tooltip(label("settings.backup.import_hint"))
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

    fn export_file(&mut self, parts: &BTreeSet<Part>, win: &mut Window, cx: &mut Context<Self>) {
        self.collect_terminal_design(cx);
        if parts.contains(&Part::Startup) && !self.save_startup_paths(cx) {
            return;
        }
        if parts.contains(&Part::Viewers) {
            self.collect_patterns(cx);
        }
        let plugins = if parts.contains(&Part::Plugins) {
            match self.plugins.snapshot(cx) {
                Ok(p) => Some(p),
                Err(e) => return self.finish_file(Err(e), cx),
            }
        } else {
            None
        };
        let backup = match Backup::new(&self.draft, parts, plugins) {
            Ok(backup) => backup,
            Err(e) => return self.finish_file(Err(e.to_string()), cx),
        };
        let dir = std::env::home_dir().unwrap_or_default();
        let picker = cx.prompt_for_new_path(&dir, Some("itinavis-settings.json"));
        cx.spawn_in(win, async move |owner, cx| {
            let result = match picker.await {
                Ok(Ok(Some(path))) => {
                    let write = cx.background_spawn(async move { backup.write(&path) });
                    write
                        .await
                        .map(|_| label("settings.backup.exported"))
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
            prompt: Some(label("settings.backup.import").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = match picker.await {
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    cx.background_spawn(async move { Backup::load(&path) })
                        .await
                        .map_err(|e| format!("{} · {e}", label("settings.backup.import_error")))
                }
                Ok(Err(e)) => Err(e.to_string()),
                _ => return,
            };
            let _ = owner.update_in(cx, |s, win, cx| match result {
                Ok(backup) => s.choose_parts(Some(backup), win, cx),
                Err(error) => s.finish_file(Err(error), cx),
            });
        })
        .detach();
    }

    fn stage_backup(
        &mut self,
        mut data: Backup,
        parts: &BTreeSet<Part>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        self.collect_terminal_design(cx);
        let draft = data
            .adapt(&self.draft, parts)
            .map_err(|e| format!("{} · {e}", label("settings.backup.import_error")))?;
        // Validate every selected section before changing any part of the draft.
        let servers = data
            .servers
            .filter(|_| parts.contains(&Part::Servers))
            .map(remote::ServerBackup::prepare)
            .transpose()
            .map_err(label)?;
        let keys = data
            .keys
            .filter(|_| parts.contains(&Part::Keys))
            .map(remote::KeyBackup::prepare)
            .transpose()
            .map_err(label)?;
        let skipped = if let Some(plugins) = data.plugins.filter(|_| parts.contains(&Part::Plugins))
        {
            self.plugins.import(plugins, &data.installed, win, cx)?
        } else {
            0
        };
        self.draft = draft;
        self.terminal_design = None;
        self.editor_controls = None;
        self.viewer_picker = None;
        self.sync_scroll_speed(win, cx);
        if parts.contains(&Part::Terminal)
            && !terminal::Appearance::preferred(&self.draft, cx).uses_custom_font()
        {
            self.draft.terminal_font = None;
        }
        if parts.contains(&Part::Interface) {
            self.preview(win, cx);
        }
        if parts.contains(&Part::Viewers) {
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
        }
        if parts.contains(&Part::Startup) {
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
        }
        if parts.contains(&Part::Terminal) {
            self.update_session = false;
        }
        if parts.contains(&Part::Panes) {
            self.current = false;
        }
        let mut message = label("settings.backup.imported");
        if parts.contains(&Part::Plugins) {
            message.push(' ');
            message.push_str(&label("settings.backup.sections.restart"));
        }
        if skipped > 0 {
            message.push_str(&format!(" {} {skipped}", label("settings.skipped")));
        }
        if let Some(servers) = servers {
            if servers.skipped > 0 {
                message.push_str(&format!(
                    " {} {}",
                    label("settings.backup.sections.skipped_servers"),
                    servers.skipped
                ));
            }
            self.pending_import.servers = Some(servers);
        }
        if let Some(keys) = keys {
            if keys.skipped > 0 {
                message.push_str(&format!(
                    " {} {}",
                    label("settings.backup.sections.skipped_keys"),
                    keys.skipped
                ));
            }
            self.pending_import.keys = Some(keys);
        }
        Ok(message)
    }
}
