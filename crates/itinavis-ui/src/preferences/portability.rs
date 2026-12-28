//! Explicit transfer of selected settings. Credentials stay in the local vault.
//! Managed identities can travel separately, still sealed with their own passwords.
mod backup;
mod chooser;
mod password;
mod settings_file;
#[cfg(test)]
mod tests;

use super::*;
use crate::plugin_settings::State;
use backup::Backup;
use chooser::{Chooser, Part};
use gpui_kit::component::notification::Notification;
use password::{NewPassword, Password, PasswordDialog};
use settings_file::SettingsFile;
use std::collections::BTreeSet;
use std::io;
use zeroize::Zeroizing;

impl Workspace {
    pub(crate) fn export_settings(&self, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        Chooser::open(None, true, win, cx, move |_, parts, password, win, cx| {
            let Some(workspace) = owner.upgrade() else {
                return;
            };
            let settings = workspace.read(cx).settings.clone();
            let parts = parts.clone();
            let snapshot = cx.background_spawn(async move {
                let plugins = parts
                    .contains(&Part::Plugins)
                    .then(crate::plugin_settings::Draft::read)
                    .transpose()?
                    .map(|draft| draft.snapshot());
                Backup::new(&settings, &parts, plugins)
            });
            win.spawn(cx, async move |cx| {
                let result = snapshot.await;
                let _ = cx.update(|win, cx| match result {
                    Ok(backup) => export_to_path(backup, password, None, win, cx),
                    Err(error) => win.push_notification(Notification::error(error.to_string()), cx),
                });
            })
            .detach();
        });
    }

    pub(crate) fn master_password(&self, win: &mut Window, cx: &mut Context<Self>) {
        if PasswordDialog::workspace(win, cx).is_err() {
            win.push_notification(Notification::error(label("master.failed")), cx);
        }
    }

    pub(crate) fn configuration_passphrase(&self, win: &mut Window, cx: &mut Context<Self>) {
        select_file(None, win, cx);
    }
}

fn export_to_path(
    backup: Backup,
    password: Option<Password>,
    owner: Option<WeakEntity<Preferences>>,
    win: &mut Window,
    cx: &mut App,
) {
    let dir = std::env::home_dir().unwrap_or_default();
    let picker = cx.prompt_for_new_path(&dir, Some("itinavis-settings.json"));
    win.spawn(cx, async move |cx| {
        let result = match picker.await {
            Ok(Ok(Some(path))) => {
                let write = cx.background_spawn(async move {
                    backup.export(&path, password.as_ref().map(|value| value.as_str()))
                });
                write
                    .await
                    .map(|_| label("settings.backup.exported"))
                    .map_err(|e| e.to_string())
            }
            Ok(Err(e)) => Err(e.to_string()),
            _ => return,
        };
        let _ = cx.update(|win, cx| {
            if let Some(owner) = owner {
                let _ = owner.update(cx, |s, cx| s.finish_file(result, cx));
            } else {
                win.push_notification(
                    match result {
                        Ok(message) => Notification::success(message),
                        Err(message) => Notification::error(message),
                    },
                    cx,
                );
            }
        });
    })
    .detach();
}

enum SelectedFile {
    Import(Box<Backup>),
    Password(std::path::PathBuf, SettingsFile),
}

fn select_file(owner: Option<WeakEntity<Preferences>>, win: &mut Window, cx: &mut App) {
    let picker = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(
            label(if owner.is_some() {
                "settings.backup.import"
            } else {
                "settings.backup.password.title"
            })
            .into(),
        ),
    });
    win.spawn(cx, async move |cx| {
        let result = match picker.await {
            Ok(Ok(Some(paths))) => {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                let importing = owner.is_some();
                cx.background_spawn(async move {
                    let file = SettingsFile::read(&path)?;
                    if importing && !file.protected {
                        file.open("")
                            .map(|data| SelectedFile::Import(Box::new(data)))
                    } else {
                        Ok(SelectedFile::Password(path, file))
                    }
                })
                .await
                .map_err(|e| format!("{} · {e}", label("settings.backup.import_error")))
            }
            Ok(Err(e)) => Err(e.to_string()),
            _ => return,
        };
        let _ = cx.update(|win, cx| match result {
            Ok(SelectedFile::Import(backup)) => {
                if let Some(owner) = owner {
                    let _ = owner.update(cx, |s, cx| s.choose_parts(Some(*backup), win, cx));
                }
            }
            Ok(SelectedFile::Password(path, file)) => {
                PasswordDialog::open(path, file, owner, win, cx)
            }
            Err(error) => {
                if let Some(owner) = owner {
                    let _ = owner.update(cx, |s, cx| s.finish_file(Err(error), cx));
                } else {
                    win.push_notification(Notification::error(error), cx);
                }
            }
        });
    })
    .detach();
}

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
                    .on_click(
                        cx.listener(|_, _, win, cx| select_file(Some(cx.weak_entity()), win, cx)),
                    ),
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

    fn choose_parts(&self, backup: Option<Backup>, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        Chooser::open(
            backup,
            self.plugins.ready(),
            win,
            cx,
            move |data, parts, password, win, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if let Some(data) = data {
                        let result = s.stage_backup(data, parts, win, cx);
                        s.finish_file(result, cx);
                    } else {
                        s.export_file(parts, password, win, cx);
                    }
                });
            },
        );
    }

    fn export_file(
        &mut self,
        parts: &BTreeSet<Part>,
        password: Option<Password>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        export_to_path(backup, password, Some(cx.weak_entity()), win, cx);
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
