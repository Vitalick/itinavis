//! Import an explicitly selected session export. No paths or commands from
//! the source are executed. Account secrets and private keys stay out of JSON.
use super::{Catalog, Manager, Plugin, Profile, Storage, catalog, enabled};
use itinavis_ui_components::{Button, DropdownMenu};

mod destination;
mod entries;
mod options;
mod review;
#[cfg(test)]
mod tests;
mod text;
mod tree;
mod xml;
use entries::{CommandChoice, Entry, Section};

#[derive(Clone, Copy)]
pub(super) enum Source {
    Toml,
    Text,
    Xml,
    Undo,
}

impl Source {
    fn title(self) -> &'static str {
        match self {
            Self::Toml => "legacy.pick",
            Self::Text => "legacy.text.title",
            Self::Xml => "legacy.xml.title",
            Self::Undo => "legacy.undo.action",
        }
    }
}
use crate::commands::buttons;
use crate::controls::Checkbox;
use crate::settings::Settings;
use gpui_kit::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollStrategy, Styled, UniformListScrollHandle, WeakEntity, Window,
    component::{
        ActiveTheme, Disableable, Sizable, WindowExt,
        button::ButtonVariants,
        menu::{PopupMenu, PopupMenuItem},
    },
    div,
    prelude::FluentBuilder,
    px, rems,
};
use itinavis::label;
use itinavis_plugins::{dispatch_bytes, import as rules};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
};

#[derive(Deserialize)]
struct Folder {
    name: String,
    #[serde(default)]
    folders: Vec<Folder>,
    #[serde(default)]
    sessions: Vec<Session>,
    #[serde(default)]
    commands: Vec<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct Session {
    id: String,
    name: String,
    protocol: String,
    host: String,
    port: u16,
    username: String,
    initial_directory: Option<String>,
    s3: Option<Bucket>,
}
#[derive(Deserialize)]
struct Bucket {
    bucket: String,
    region: String,
}

fn translate(operation: u32, text: &str) -> u64 {
    dispatch_bytes(Plugin::Import, operation, text.as_bytes()).unwrap_or_default()
}

fn check_format() -> Result<(), &'static str> {
    if translate(rules::FORMAT, rules::VERSION) == 1 {
        Ok(())
    } else {
        Err("plugins.unavailable")
    }
}

fn read_utf8(
    path: &Path,
    invalid: &'static str,
) -> Result<zeroize::Zeroizing<String>, &'static str> {
    check_format()?;
    let mut text = zeroize::Zeroizing::new(String::new());
    std::fs::File::open(path)
        .map_err(|_| invalid)?
        .take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| invalid)?;
    if text.len() > 4 * 1024 * 1024 {
        return Err(invalid);
    }
    Ok(text)
}

fn classify(protocol: &str) -> u64 {
    translate(rules::PROTOCOL, protocol)
}

fn blocker(plugin: Plugin) -> Option<&'static str> {
    if enabled(plugin) {
        return None;
    }
    let dependency = itinavis_plugins::registry()
        .entries()
        .iter()
        .find(|entry| entry.id == plugin.id())
        .and_then(|entry| entry.blocked_by.first())
        .map(String::as_str);
    Some(dependency.unwrap_or(plugin.id()))
}

#[derive(Default)]
struct Report {
    name_conflict: bool,
    terminal_profile: Option<String>,
    profile_font: bool,
    missing: Option<&'static str>,
    also_sftp: bool,
    omitted: BTreeSet<options::Part>,
    original_auth: Option<String>,
    inherited: bool,
    external_key: bool,
    needs_method: bool,
    review: BTreeSet<String>,
    unknown: usize,
}

impl Report {
    fn issue(&self, p: &Profile) -> Option<&'static str> {
        p.validate().err().or_else(|| {
            (self.needs_method && p.agent.is_none()).then_some("legacy.review.method_required")
        })
    }
}

struct Choice {
    report: Report,
    title: String,
    group: String,
    name: String,
    protocol: String,
    profile: Option<Profile>,
    reason: Option<&'static str>,
    checked: bool,
}

impl Choice {
    fn named_issue(&self) -> Option<String> {
        let reason = self.issue_label()?;
        let name = if self.name.is_empty() {
            label("legacy.review.unnamed")
        } else {
            self.name.clone()
        };
        let path = if self.group.is_empty() {
            name
        } else {
            format!("{}/{name}", self.group)
        };
        Some(format!("{path} - {reason}"))
    }

    fn issue_label(&self) -> Option<String> {
        let issue = self.reason.map(|key| match self.report.missing {
            Some(plugin) => format!("{plugin} · {}", label(key)),
            None => label(key),
        });
        if self.report.name_conflict {
            let conflict = label("legacy.xml.name_taken");
            return Some(match issue {
                Some(issue) => format!("{conflict} · {issue}"),
                None => conflict,
            });
        }
        issue
    }

    fn has_issue(&self) -> bool {
        self.reason.is_some() || self.report.name_conflict
    }

    // Unknown authentication can be fixed in the preview. Keep the selection
    // independent of readiness, so a bulk edit never selects an excluded row.
    fn selectable(&self) -> bool {
        self.profile.is_some()
            && matches!(self.reason, None | Some("legacy.review.method_required"))
    }

    fn in_scope(&self, issues_only: bool) -> bool {
        self.selectable() && (!issues_only || self.has_issue())
    }
}

#[derive(Default)]
struct Plan {
    rows: Vec<Choice>,
    xml: bool,
    excluded: Vec<String>,
    unknown_sections: usize,
    commands: Vec<CommandChoice>,
    saved_commands: BTreeMap<String, String>,
    skipped_commands: usize,
    ids: BTreeSet<uuid::Uuid>,
}

impl Session {
    fn profile(self, group: &str, catalog: &Catalog, class: u64) -> Result<Profile, &'static str> {
        let mut p = Profile {
            id: catalog.new_id(),
            name: self.name.trim().to_owned(),
            group: group.into(),
            favorite: false,
            storage: None,
            host: self.host,
            user: self.username,
            port: self.port,
            private_key: String::new(),
            agent: None,
            prefs: Default::default(),
        };
        match class {
            rules::SFTP | rules::SSH => {
                p.prefs.mode = Some(if class == rules::SFTP {
                    catalog::Mode::Files
                } else {
                    catalog::Mode::Terminal
                });
                p.prefs.remote_dir = self.initial_directory.filter(|s| !s.is_empty());
            }
            rules::S3 => {
                let bucket = self.s3.ok_or("s3.invalid")?;
                let prefix = self.initial_directory.unwrap_or_default();
                let settings = itinavis_storage::S3Profile {
                    endpoint: std::mem::take(&mut p.host),
                    bucket: bucket.bucket,
                    region: bucket.region,
                    prefix,
                    path_style: true,
                    read_only: true,
                    ..Default::default()
                };
                p.user.clear();
                p.port = 0;
                // Never activate imported environment credentials for a user-supplied endpoint.
                p.storage = Some(Storage::S3 {
                    settings,
                    ask: true,
                });
            }
            rules::FTP | rules::FTPS if itinavis_ssh::valid_host(&p.host) && p.port != 0 => {
                let mut url = format!(
                    "{}://{}:{}/",
                    if class == rules::FTPS { "ftps" } else { "ftp" },
                    p.host,
                    p.port
                );
                if let Some(dir) = self.initial_directory {
                    url.push_str(dir.trim_start_matches('/'))
                }
                p.storage = Some(Storage::Ftp {
                    url,
                    user: std::mem::take(&mut p.user),
                });
                p.host.clear();
                p.port = 0;
            }
            _ => return Err("legacy.unsupported"),
        }
        p.validate()?;
        if p.name.is_empty() || p.name.contains(char::is_control) {
            return Err("ssh.profile.invalid_name");
        }
        Ok(p)
    }
}

impl Plan {
    // Keep unavailable entries visible in the tree and in the issue filter.
    // A transfer-only session must never become an SSH terminal by accident.
    fn filter_plugins(mut self, missing: impl Fn(Plugin) -> Option<&'static str>) -> Self {
        for row in &mut self.rows {
            let Some(profile) = &mut row.profile else {
                continue;
            };
            let unavailable = match &profile.storage {
                Some(storage) => storage.plugin().and_then(&missing),
                None if profile.prefs.mode == Some(catalog::Mode::Files) => missing(Plugin::Sftp),
                None => missing(Plugin::Ssh).or_else(|| {
                    let cause = missing(Plugin::Terminal)?;
                    if row.report.also_sftp && missing(Plugin::Sftp).is_none() {
                        profile.prefs.mode = Some(catalog::Mode::Files);
                        row.protocol = "SFTP".to_owned();
                        None
                    } else {
                        Some(cause)
                    }
                }),
            };
            if let Some(plugin) = unavailable {
                row.checked = false;
                row.profile = None;
                row.reason = Some("plugins.unavailable");
                row.report.missing = Some(plugin);
            }
        }
        self
    }

    fn skipped_plugins(&self) -> BTreeMap<&'static str, usize> {
        let mut counts = BTreeMap::new();
        for plugin in self.rows.iter().filter_map(|row| row.report.missing) {
            *counts.entry(plugin).or_default() += 1;
        }
        counts
    }

    fn plugin_notice(&self) -> Option<String> {
        let skipped = self.skipped_plugins();
        if skipped.is_empty() {
            return None;
        }
        let modules = skipped
            .into_iter()
            .map(|(id, count)| format!("{id} ({count})"))
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "{} · {modules}",
            label("legacy.fields.skipped_plugins")
        ))
    }

    fn read(path: &Path, base: &Catalog) -> Result<Self, &'static str> {
        let text = read_utf8(path, "legacy.invalid")?;
        let folder: Folder = toml::from_str(&text).map_err(|_| "legacy.invalid")?;
        let mut plan = Plan::default();
        plan.walk(folder, "", &mut base.clone())?;
        if plan.rows.is_empty() {
            return Err("legacy.invalid");
        }
        Ok(plan.filter_plugins(blocker))
    }

    fn walk(
        &mut self,
        folder: Folder,
        group: &str,
        draft: &mut Catalog,
    ) -> Result<(), &'static str> {
        self.skipped_commands += folder.commands.len();
        for session in folder.sessions {
            if self.rows.len() >= 4096 {
                return Err("legacy.invalid");
            }
            let name = session.name.clone();
            let protocol = session.protocol.clone();
            let title = format!("{group}/{} · {}", session.name, session.protocol);
            let result = (|| {
                let id = uuid::Uuid::parse_str(&session.id).map_err(|_| "legacy.invalid")?;
                if !self.ids.insert(id) {
                    return Err("legacy.duplicate");
                }
                let p = session.profile(group, draft, classify(&protocol))?;
                if draft.profiles.iter().any(|other| {
                    p.group == other.group && p.name.to_lowercase() == other.name.to_lowercase()
                }) {
                    return Err("legacy.duplicate");
                }
                draft.ensure_group(group)?;
                draft.profiles.push(p.clone());
                Ok(p)
            })();
            let reason = result.as_ref().err().copied();
            let title = if let Ok(p) = &result {
                format!("{title} · {}", p.caption())
            } else {
                title
            };
            self.rows.push(Choice {
                title,
                name,
                protocol,
                group: group.to_owned(),
                report: Report::default(),
                checked: result.is_ok(),
                profile: result.ok(),
                reason,
            });
        }
        for child in folder.folders {
            if child.name.contains('/') || child.name.is_empty() {
                return Err("server.groups.error");
            }
            let next = if group.is_empty() {
                child.name.clone()
            } else {
                format!("{group}/{}", child.name)
            };
            if !catalog::valid_group(&next) {
                return Err("server.groups.error");
            }
            self.walk(child, &next, draft)?;
        }
        Ok(())
    }

    fn apply(&self, base: &Catalog) -> Result<Catalog, &'static str> {
        if let Some(reason) = self
            .commands
            .iter()
            .filter(|c| c.checked)
            .find_map(|c| c.reason)
        {
            return Err(reason);
        }
        let mut next = base.clone();
        for row in self.rows.iter().filter(|row| row.checked) {
            if row.report.name_conflict {
                return Err("legacy.xml.name_taken");
            }
            if let Some(reason) = row.reason {
                return Err(reason);
            }
            if let Some(p) = row.effective() {
                if let Some(reason) = row.report.issue(&p) {
                    return Err(reason);
                }
                if next.profile(p.id).is_some() {
                    return Err("legacy.duplicate");
                }
                next.ensure_group(&p.group)?;
                next.profiles.push(p);
            }
        }
        next.validate()?;
        Ok(next)
    }

    // Work on the selected, filtered copies, never the source rows in the preview.
    fn link_designs(&self, added: &mut [Profile], settings: &mut Settings) {
        let rows = self
            .rows
            .iter()
            .filter(|row| row.checked && row.profile.is_some());
        for (row, server) in rows.zip(added) {
            let Some(name) = row.report.design_name() else {
                continue;
            };
            let p = &mut server.prefs;
            if server.storage.is_some()
                || name.trim() != name
                || name.is_empty()
                || name.chars().count() > 80
                || name.contains(char::is_control)
            {
                continue;
            }
            let mut source = catalog::Preferences {
                terminal_scheme: p.terminal_scheme.clone(),
                foreground: p.foreground,
                background: p.background,
                ansi_colors: p.ansi_colors,
                ..Default::default()
            };
            // A reference to a colour scheme does not own the session's font.
            if row.report.profile_font {
                source.font_family.clone_from(&p.font_family);
                source.font_size = p.font_size;
                source.face = p.face;
            } else if source.terminal_scheme.is_none() && source.foreground.is_none() {
                continue;
            }
            if source == catalog::Preferences::default() {
                continue;
            }
            let design = source.design(settings);
            let mut id = name.clone();
            let mut suffix = 2;
            while let Some(existing) = settings.terminal_profiles.get(&id) {
                if existing.as_ref() == Some(&design) {
                    break;
                }
                let tail = format!(" ({suffix})");
                id = name.chars().take(80 - tail.len()).collect::<String>() + &tail;
                suffix += 1;
            }
            settings
                .terminal_profiles
                .entry(id.clone())
                .or_insert(Some(design));
            p.terminal_profile = Some(id);
            p.terminal_scheme = None;
            p.foreground = None;
            p.background = None;
            p.ansi_colors = None;
            if row.report.profile_font {
                p.font_family = None;
                p.font_size = None;
                p.face = None;
            }
        }
    }
}

struct LegacyImportPreview {
    source: Source,
    owner: WeakEntity<Manager>,
    before: Catalog,
    plan: Plan,
    tree: tree::Tree,
    command_tree: tree::Tree,
    section: Section,
    identities: Vec<(String, String)>,
    scroll: UniformListScrollHandle,
    issues_only: bool,
}

#[test]
fn import_is_selective_never_executes_and_undo_detects_edits() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let input = temp.path().join("sessions.toml");
    std::fs::write(
        &input,
        r#"
name="root"
[[folders]]
name="Team"
[[folders.commands]]
body="DO_NOT_IMPORT"
[[folders.sessions]]
id="00000000-0000-0000-0000-000000000001"
name="server"
protocol="ssh"
host="example.org"
username="user"
port=22
auth={kind="key_file",path="DO_NOT_IMPORT"}
[[folders.sessions]]
id="00000000-0000-0000-0000-000000000001"
name="duplicate"
protocol="telnet"
host="example.org"
username="user"
port=23
[[folders.sessions]]
id="00000000-0000-0000-0000-000000000002"
name="bucket"
protocol="s3"
host="https://store.example.org"
username=""
port=443
s3={bucket="archive",region="us-east-1",use_env_credentials=true}
"#,
    )
    .unwrap();
    let original = Catalog::default();
    let mut plan = Plan::read(&input, &original).unwrap();
    assert_eq!(plan.skipped_commands, 1);
    assert_eq!(plan.rows[1].reason, Some("legacy.duplicate"));
    let all = plan.apply(&original).unwrap();
    assert!(matches!(
        all.profiles[1].storage,
        Some(Storage::S3 { ask: true, .. })
    ));
    assert!(!path.exists());
    plan.rows[2].checked = false;
    let selected = plan.apply(&original).unwrap();
    let saved = catalog::save_change(&path, &original, selected, true).unwrap();
    assert_eq!(saved.profiles.len(), 1);
    assert_eq!(saved.profiles[0].group, "Team");
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("DO_NOT_IMPORT")
    );
    let restored = catalog::before_import(&path, &saved).unwrap();
    let mut newer = saved.clone();
    newer.profiles[0].name = "Edit".into();
    assert!(catalog::before_import(&path, &newer).is_err());
    assert_eq!(catalog::save(&path, &saved, restored).unwrap(), original);
}

impl crate::Workspace {
    pub(crate) fn import_server_text(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.import_sessions(Source::Text, win, cx);
    }

    pub(crate) fn import_server_xml(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.import_sessions(Source::Xml, win, cx);
    }

    pub(crate) fn import_server_toml(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.import_sessions(Source::Toml, win, cx);
    }

    fn import_sessions(&mut self, source: Source, win: &mut Window, cx: &mut Context<Self>) {
        if !enabled(Plugin::Import) {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        // The preview holds a weak owner. Keep its manager alive even when
        // the sidebar is hidden or the window has no tabs.
        if self.servers.is_none() {
            self.servers = Some(Manager::sidebar(self, None, win, cx));
        }
        if let Some(manager) = &self.servers {
            manager.update(cx, |m, cx| m.request_import(source, win, cx));
        }
    }
}

impl Manager {
    pub(super) fn request_import(
        &mut self,
        source: Source,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.read(cx).busy {
            self.pending_import = Some(source);
        } else {
            self.open_legacy(source, win, cx);
        }
    }

    fn import_error(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.error = Some(key);
        if self.sidebar {
            let owner = self.owner.clone();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |w, cx| {
                    if !w.servers_visible() {
                        w.notice = Some(label(key));
                        cx.notify();
                    }
                });
            });
        }
        cx.notify();
    }

    pub(super) fn legacy_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let can_undo = self.store.read(cx).can_undo_import;
        crate::sidebar_tree::action(
            "legacy-menu",
            crate::assets::IconName::FileInput,
            "legacy.menu",
        )
        .tooltip(format!(
            "{} · {}",
            label("legacy.menu"),
            label("legacy.xml.title")
        ))
        .disabled(self.store.read(cx).busy || self.store.read(cx).path.is_none())
        .dropdown_menu(move |menu, _, _| Self::import_items(menu, &weak, can_undo))
    }

    pub(super) fn import_items(
        mut menu: PopupMenu,
        weak: &WeakEntity<Self>,
        can_undo: bool,
    ) -> PopupMenu {
        for source in [Source::Xml, Source::Text]
            .into_iter()
            .chain(can_undo.then_some(Source::Undo))
        {
            let owner = weak.clone();
            if matches!(source, Source::Undo) {
                menu = menu.separator();
            }
            let item = crate::menus::action_icon(
                source.title(),
                PopupMenuItem::new(label(source.title())),
            );
            menu = menu.item(item.on_click(move |_, win, cx| {
                let _ = owner.update(cx, |m, cx| m.open_legacy(source, win, cx));
            }));
        }
        menu
    }

    pub(super) fn open_legacy(&mut self, source: Source, win: &mut Window, cx: &mut Context<Self>) {
        if !enabled(Plugin::Import) {
            self.import_error("plugins.unavailable", cx);
            return;
        }
        let Some(path) = self.store.read(cx).path.clone() else {
            self.import_error("ssh.profile.read_error", cx);
            return;
        };
        let before = self.store.read(cx).data.clone();
        let picker = (!matches!(source, Source::Undo)).then(|| {
            cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(label(source.title()).into()),
            })
        });
        cx.spawn_in(win, async move |owner, cx| {
            let selected = if let Some(picker) = picker {
                let Ok(Ok(Some(mut files))) = picker.await else {
                    return;
                };
                let Some(file) = files.pop() else { return };
                Some(file)
            } else {
                None
            };
            let base = before.clone();
            let identities = if matches!(source, Source::Xml) && enabled(Plugin::Ssh) {
                cx.background_spawn(async move {
                    super::keyring::identities()
                        .into_iter()
                        .map(|k| (k.name, k.id.to_string_lossy().to_string()))
                        .collect::<Vec<_>>()
                })
                .await
            } else {
                vec![]
            };
            let result = cx
                .background_spawn(async move {
                    if let Some(input) = selected {
                        if matches!(source, Source::Xml) {
                            Plan::read_xml(&input, &base)
                                .map(|mut plan| {
                                    plan.check_library(
                                        &path.with_file_name("terminal-commands.json"),
                                        &base,
                                    );
                                    plan
                                })
                                .map(Ok)
                        } else if matches!(source, Source::Text) {
                            Plan::read_text(&input, &base).map(Ok)
                        } else {
                            Plan::read(&input, &base).map(Ok)
                        }
                    } else {
                        catalog::before_import(&path, &base).map(Err)
                    }
                })
                .await;
            let _ = owner.update_in(cx, |m, win, cx| {
                let weak = cx.weak_entity();
                match result {
                    Err(key) => m.import_error(key, cx),
                    Ok(Ok(plan)) => {
                        LegacyImportPreview::open(weak, before, plan, identities, source, win, cx);
                    }
                    Ok(Err(restore)) => {
                        let explanation = format!(
                            "{}\n\n{} · {}     {} · {}",
                            label("legacy.undo.description"),
                            label("server.catalog.profiles"),
                            before.profiles.len().saturating_sub(restore.profiles.len()),
                            label("server.catalog.groups"),
                            before.groups.len().saturating_sub(restore.groups.len())
                        );
                        win.open_alert_dialog(cx, move |d, _, _| {
                            let (weak, before, restore) =
                                (weak.clone(), before.clone(), restore.clone());
                            d.confirm()
                                .title(label("legacy.undo.title"))
                                .description(explanation.clone())
                                .footer(buttons("legacy.undo.button"))
                                .on_ok(move |_, win, cx| {
                                    let _ = weak.update(cx, |m, cx| {
                                        m.commit_legacy(&before, restore.clone(), None, win, cx)
                                    });
                                    true
                                })
                        });
                    }
                }
            });
        })
        .detach();
    }

    fn commit_legacy(
        &mut self,
        base: &Catalog,
        mut next: Catalog,
        plan: Option<&Plan>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.read(cx);
        if &store.data != base || store.busy {
            self.import_error("ssh.profile.conflict", cx);
            return;
        }
        if let Some(plan) = plan.filter(|plan| plan.xml) {
            let Some(owner) = self.owner.upgrade() else {
                return;
            };
            let mut settings = owner.read(cx).settings.clone();
            plan.link_designs(&mut next.profiles[base.profiles.len()..], &mut settings);
            let designs_changed =
                settings.terminal_profiles != owner.read(cx).settings.terminal_profiles;
            let commands = plan.selected_commands();
            if designs_changed || !commands.is_empty() {
                let Some(path) = store.path.clone() else {
                    return;
                };
                let commands_path = path.with_file_name("terminal-commands.json");
                let mut error = "ssh.profile.write_error";
                let result = super::ServerImport::save_profiles_with(
                    path.clone(),
                    base.clone(),
                    next,
                    || {
                        let save_settings = || {
                            if designs_changed {
                                settings.save()
                            } else {
                                Ok(())
                            }
                        };
                        if !commands.is_empty() {
                            error = "legacy.xml.commands_error";
                            crate::terminal::Library::import_commands(
                                &commands_path,
                                &commands,
                                save_settings,
                                &owner,
                                cx,
                            )
                        } else {
                            save_settings()
                        }
                    },
                );
                match result {
                    Ok(saved) => {
                        if designs_changed {
                            owner.update(cx, |w, cx| {
                                w.settings = settings;
                                w.share_settings(cx);
                                cx.notify();
                            });
                        }
                        self.store.update(cx, |store, cx| {
                            store.can_undo_import = catalog::before_import(&path, &saved).is_ok();
                            store.replace_data(saved, cx);
                            store.error = None;
                            cx.notify();
                        });
                        self.error = None;
                    }
                    Err(_) => self.import_error(error, cx),
                }
                return;
            }
        }
        self.save_catalog(next, None, plan.is_some(), win, cx);
    }
}

impl LegacyImportPreview {
    fn open(
        owner: WeakEntity<Manager>,
        before: Catalog,
        plan: Plan,
        identities: Vec<(String, String)>,
        source: Source,
        win: &mut Window,
        cx: &mut Context<Manager>,
    ) -> Entity<Self> {
        let view = cx.new(|_| Self {
            source,
            owner,
            before,
            tree: tree::Tree::new(plan.rows.iter().map(|r| r.group.as_str())),
            command_tree: tree::Tree::new(plan.commands.iter().map(|c| c.group.as_str())),
            section: if plan.rows.is_empty() {
                Section::Commands
            } else {
                Section::Servers
            },
            plan,
            identities,
            scroll: UniformListScrollHandle::default(),
            issues_only: false,
        });
        let content = view.clone();
        win.open_dialog(cx, move |d, win, cx| {
            let width = (win.viewport_size().width * 0.93).min(win.rem_size() * 76.);
            crate::controls::import_dialog_layout(d, 0.035, win, cx)
                .title(label(source.title()))
                .width(width)
                .child(content.clone())
        });
        view
    }

    fn mark_entries(
        &mut self,
        entries: impl IntoIterator<Item = Entry>,
        issues_only: bool,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        for entry in entries {
            if entry.state(&self.plan).in_scope(issues_only) {
                entry.set_checked(&mut self.plan, checked);
            }
        }
        self.plan.refresh_names(&self.before);
        cx.notify();
    }

    fn set_all(&mut self, checked: bool, cx: &mut Context<Self>) {
        self.mark_entries(
            self.section.entries(&self.plan),
            self.issues_only,
            checked,
            cx,
        );
    }

    fn section_control(&self, section: Section, cx: &Context<Self>) -> gpui_kit::Div {
        use gpui_kit::component::Selectable;
        let (check_id, button_id, title) = match section {
            Section::Servers => (
                "legacy-servers",
                "legacy-server-section",
                "legacy.xml.servers",
            ),
            Section::Commands => (
                "legacy-commands",
                "legacy-command-section",
                "legacy.xml.commands",
            ),
        };
        let items = section.entries(&self.plan);
        let mut selected = 0;
        let mut selectable = 0;
        let mut total = 0;
        for entry in items {
            let state = entry.state(&self.plan);
            total += 1;
            selectable += usize::from(state.selectable);
            selected += usize::from(state.checked);
        }
        let title = format!("{} {selected}/{total}", label(title));
        div()
            .flex()
            .gap_1()
            .items_center()
            .child(
                Checkbox::new(check_id)
                    .accessibility_label(title.clone())
                    .checked(selectable > 0 && selected == selectable)
                    .mixed(selected > 0 && selected < selectable)
                    .disabled(selectable == 0)
                    .on_change(cx.listener(move |v, on, _, cx| {
                        v.mark_entries(section.entries(&v.plan), false, *on, cx);
                    })),
            )
            .child(
                Button::new(button_id)
                    .small()
                    .selected(self.section == section)
                    .toggled(self.section == section)
                    .label(title)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.section = section;
                        v.issues_only = false;
                        v.scroll.scroll_to_item(0, ScrollStrategy::Top);
                        cx.notify();
                    })),
            )
    }

    fn sections(&self, cx: &Context<Self>) -> gpui_kit::Div {
        let (selected, total) = self.field_counts();
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .items_center()
            .when(!self.plan.rows.is_empty(), |d| {
                d.child(self.section_control(Section::Servers, cx))
            })
            .when(!self.plan.commands.is_empty(), |d| {
                d.child(self.section_control(Section::Commands, cx))
            })
            .when(!self.plan.rows.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Checkbox::new("legacy-check-fields")
                                .accessibility_label(label("legacy.fields.title"))
                                .checked(total > 0 && selected == total)
                                .mixed(selected > 0 && selected < total)
                                .disabled(total == 0)
                                .on_change(cx.listener(|v, on, _, cx| v.set_fields(*on, cx))),
                        )
                        .child(
                            Button::new("legacy-fields")
                                .small()
                                .label(format!(
                                    "{} {selected}/{total}",
                                    label("legacy.fields.title")
                                ))
                                .disabled(total == 0)
                                .on_click(cx.listener(|p, _, win, cx| p.options(None, win, cx))),
                        ),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("legacy-report")
                    .small()
                    .label(label("legacy.review.overview"))
                    .on_click(cx.listener(|p, _, win, cx| p.overview(win, cx))),
            )
    }
}

impl Render for LegacyImportPreview {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = || {
            self.section
                .entries(&self.plan)
                .map(|id| id.state(&self.plan))
        };
        let problems = items().filter(|s| s.issue).count();
        let can_select =
            |on: bool| items().any(|s| s.in_scope(self.issues_only) && s.checked != on);
        let servers = self.section == Section::Servers;
        let count = self.plan.rows.iter().filter(|r| r.checked).count();
        let has_commands = self.plan.commands.iter().any(|c| c.checked);
        let pending = self
            .plan
            .rows
            .iter()
            .filter(|r| r.checked)
            .find_map(Choice::named_issue)
            .or_else(|| {
                self.plan
                    .commands
                    .iter()
                    .filter(|c| c.checked)
                    .find_map(|c| c.reason.map(|key| format!("{} - {}", c.path(), label(key))))
            });
        let height =
            (win.viewport_size().height * 0.93 - win.rem_size() * 6.5).max(win.rem_size() * 11.);
        div()
            .flex()
            .flex_col()
            .h(height)
            .min_w_0()
            .gap_2()
            .text_sm()
            .when(self.plan.xml, |d| d.child(self.sections(cx)))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(match self.source {
                        Source::Text => "legacy.text.hint",
                        Source::Xml if servers => "legacy.xml.hint",
                        Source::Xml => "legacy.xml.commands_hint",
                        _ => "legacy.explain",
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .child(
                        Button::new("legacy-issues")
                            .small()
                            .label(if self.issues_only {
                                label("legacy.review.all_rows")
                            } else {
                                format!("{} ({problems})", label("legacy.review.issues"))
                            })
                            .disabled(problems == 0 && !self.issues_only)
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.issues_only = !p.issues_only;
                                p.scroll.scroll_to_item(0, ScrollStrategy::Top);
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1().min_w_0())
                    .when(self.plan.xml && servers, |d| d.child(self.source_bar(cx))),
            )
            .when(servers, |d| {
                d.when_some(self.plan.plugin_notice(), |d, notice| {
                    d.child(div().text_xs().text_color(cx.theme().danger).child(notice))
                })
            })
            .child(self.tree_view(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .when(matches!(self.source, Source::Text), |d| {
                        d.child(format!(
                            "{} {count}/{}",
                            label("legacy.selected"),
                            self.plan.rows.len()
                        ))
                    })
                    .when(matches!(self.source, Source::Toml), |d| {
                        d.child(format!(
                            "{} {count}/{} · {} {}",
                            label("legacy.selected"),
                            self.plan.rows.len(),
                            label("legacy.commands"),
                            self.plan.skipped_commands
                        ))
                    })
                    .when(self.plan.xml && servers, |d| {
                        let customized = self
                            .plan
                            .rows
                            .iter()
                            .filter(|r| r.checked && !r.report.omitted.is_empty())
                            .count();
                        let inherited = self
                            .plan
                            .rows
                            .iter()
                            .filter(|r| r.checked && r.report.inherited)
                            .count();
                        let external = self
                            .plan
                            .rows
                            .iter()
                            .filter(|r| r.checked && r.report.external_key)
                            .count();
                        d.child(div().text_color(cx.theme().muted_foreground).child(format!(
                            "{} {inherited} · {} {external}",
                            label("legacy.review.inherited"),
                            label("legacy.keys")
                        )))
                        .when(customized > 0, |d| {
                            d.child(format!(
                                "{} {customized}",
                                label("legacy.fields.customized")
                            ))
                        })
                    })
                    .when_some(pending.clone(), |d, issue| {
                        d.child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_color(cx.theme().danger)
                                .child(issue),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("legacy-select")
                            .small()
                            .label(label("legacy.select_all"))
                            .disabled(!can_select(true))
                            .on_click(cx.listener(|v, _, _, cx| v.set_all(true, cx))),
                    )
                    .child(
                        Button::new("legacy-clear")
                            .small()
                            .label(label("legacy.clear"))
                            .disabled(!can_select(false))
                            .on_click(cx.listener(|v, _, _, cx| v.set_all(false, cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("legacy-apply")
                            .primary()
                            .label(label("legacy.import"))
                            .disabled((count == 0 && !has_commands) || pending.is_some())
                            .on_click(cx.listener(|p, _, win, cx| {
                                let _ = p.owner.update(cx, |m, cx| match p.plan.apply(&p.before) {
                                    Ok(next) => {
                                        m.commit_legacy(&p.before, next, Some(&p.plan), win, cx)
                                    }
                                    Err(k) => {
                                        m.error = Some(k);
                                        cx.notify()
                                    }
                                });
                                win.close_dialog(cx);
                            })),
                    ),
            )
    }
}
