//! Import an explicitly selected sessions.toml. No paths or commands from
//! the source are executed. Account secrets and private keys stay out of JSON.
use super::{Catalog, Manager, Profile, Storage, catalog};
use crate::commands::buttons;
use crate::controls::Checkbox;
use gpui_kit::{
    AppContext, Context, IntoElement, ParentElement, Render, Styled, WeakEntity, Window,
    component::{
        Disableable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
    },
    div, px,
};
use itinavis::label;
use serde::Deserialize;
use std::{collections::BTreeSet, io::Read, path::Path};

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

struct Choice {
    title: String,
    profile: Option<Profile>,
    reason: Option<&'static str>,
    checked: bool,
}

#[derive(Default)]
struct Plan {
    rows: Vec<Choice>,
    skipped_commands: usize,
    ids: BTreeSet<uuid::Uuid>,
}

impl Session {
    fn profile(self, group: &str, catalog: &Catalog) -> Result<Profile, &'static str> {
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
        match self.protocol.to_ascii_lowercase().as_str() {
            "sftp" | "ssh" | "ssh2" => {
                p.prefs.mode = Some(if self.protocol.eq_ignore_ascii_case("sftp") {
                    catalog::Mode::Files
                } else {
                    catalog::Mode::Terminal
                });
                p.prefs.remote_dir = self.initial_directory.filter(|s| !s.is_empty());
            }
            "s3" => {
                let bucket = self.s3.ok_or("s3_invalid")?;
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
            "ftp" | "ftps" if itinavis_ssh::valid_host(&p.host) && p.port != 0 => {
                let mut url = format!(
                    "{}://{}:{}/",
                    self.protocol.to_ascii_lowercase(),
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
            _ => return Err("legacy_unsupported"),
        }
        p.validate()?;
        if p.name.is_empty() || p.name.contains(char::is_control) {
            return Err("ssh_invalid_name");
        }
        Ok(p)
    }
}

impl Plan {
    fn read(path: &Path, base: &Catalog) -> Result<Self, &'static str> {
        let mut text = zeroize::Zeroizing::new(String::new());
        std::fs::File::open(path)
            .map_err(|_| "legacy_invalid")?
            .take(4 * 1024 * 1024 + 1)
            .read_to_string(&mut text)
            .map_err(|_| "legacy_invalid")?;
        if text.len() > 4 * 1024 * 1024 {
            return Err("legacy_invalid");
        }
        let folder: Folder = toml::from_str(&text).map_err(|_| "legacy_invalid")?;
        let mut plan = Plan::default();
        plan.walk(folder, "", &mut base.clone())?;
        if plan.rows.is_empty() {
            return Err("legacy_invalid");
        }
        Ok(plan)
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
                return Err("legacy_invalid");
            }
            let title = format!("{group}/{} · {}", session.name, session.protocol);
            let result = (|| {
                let id = uuid::Uuid::parse_str(&session.id).map_err(|_| "legacy_invalid")?;
                if !self.ids.insert(id) {
                    return Err("legacy_duplicate");
                }
                let p = session.profile(group, draft)?;
                if draft.profiles.iter().any(|other| {
                    p.group == other.group && p.name.to_lowercase() == other.name.to_lowercase()
                }) {
                    return Err("legacy_duplicate");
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
                checked: result.is_ok(),
                profile: result.ok(),
                reason,
            });
        }
        for child in folder.folders {
            if child.name.contains('/') || child.name.is_empty() {
                return Err("server_group_error");
            }
            let next = if group.is_empty() {
                child.name.clone()
            } else {
                format!("{group}/{}", child.name)
            };
            if !catalog::valid_group(&next) {
                return Err("server_group_error");
            }
            self.walk(child, &next, draft)?;
        }
        Ok(())
    }

    fn apply(&self, base: &Catalog) -> Result<Catalog, &'static str> {
        let mut next = base.clone();
        for row in self.rows.iter().filter(|row| row.checked) {
            if let Some(p) = &row.profile {
                if next.profile(p.id).is_some() {
                    return Err("legacy_duplicate");
                }
                next.ensure_group(&p.group)?;
                next.profiles.push(p.clone());
            }
        }
        next.validate()?;
        Ok(next)
    }
}

struct Preview {
    owner: WeakEntity<Manager>,
    before: Catalog,
    plan: Plan,
    page: usize,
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
    assert_eq!(plan.rows[1].reason, Some("legacy_duplicate"));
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

impl Manager {
    pub(super) fn legacy_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        Button::new("legacy-menu")
            .ghost()
            .xsmall()
            .label("TOML")
            .disabled(self.store.read(cx).busy || self.store.read(cx).path.is_none())
            .dropdown_menu(move |menu, _, _| {
                let (read, undo) = (weak.clone(), weak.clone());
                menu.item(
                    PopupMenuItem::new(label("legacy_pick")).on_click(move |_, win, cx| {
                        let _ = read.update(cx, |m, cx| m.open_legacy(false, win, cx));
                    }),
                )
                .item(
                    PopupMenuItem::new(label("legacy_undo")).on_click(move |_, win, cx| {
                        let _ = undo.update(cx, |m, cx| m.open_legacy(true, win, cx));
                    }),
                )
            })
    }

    fn open_legacy(&mut self, undo: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.store.read(cx).path.clone() else {
            return;
        };
        let before = self.store.read(cx).data.clone();
        let picker = (!undo).then(|| {
            cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(label("legacy_pick").into()),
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
            let result = cx
                .background_spawn(async move {
                    if let Some(input) = selected {
                        Plan::read(&input, &base).map(Ok)
                    } else {
                        catalog::before_import(&path, &base).map(Err)
                    }
                })
                .await;
            let _ = owner.update_in(cx, |m, win, cx| {
                let weak = cx.weak_entity();
                match result {
                    Err(key) => {
                        m.error = Some(key);
                        cx.notify()
                    }
                    Ok(Ok(plan)) => {
                        let preview = cx.new(|_| Preview {
                            owner: weak,
                            before,
                            plan,
                            page: 0,
                        });
                        win.open_dialog(cx, move |d, _, _| {
                            d.title(label("legacy_pick"))
                                .width(px(640.))
                                .child(preview.clone())
                        });
                    }
                    Ok(Err(restore)) => {
                        win.open_alert_dialog(cx, move |d, _, _| {
                            let (weak, before, restore) =
                                (weak.clone(), before.clone(), restore.clone());
                            d.confirm()
                                .title(label("legacy_undo"))
                                .button_props(buttons("legacy_undo"))
                                .on_ok(move |_, win, cx| {
                                    let _ = weak.update(cx, |m, cx| {
                                        m.commit_legacy(&before, restore.clone(), false, win, cx)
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
        next: Catalog,
        import: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.read(cx);
        if &store.data != base || store.busy {
            self.error = Some("ssh_conflict");
            cx.notify();
            return;
        }
        self.save_catalog(next, None, import, win, cx);
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pages = self.plan.rows.len().div_ceil(6);
        let count = self.plan.rows.iter().filter(|r| r.checked).count();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(label("legacy_explain"))
            .child(format!(
                "{} {} · {count}/{}",
                label("legacy_commands"),
                self.plan.skipped_commands,
                self.plan.rows.len()
            ))
            .children(
                self.plan
                    .rows
                    .iter()
                    .enumerate()
                    .skip(self.page * 6)
                    .take(6)
                    .map(|(i, row)| {
                        let mut text = row.title.clone();
                        if let Some(reason) = row.reason {
                            text.push_str(&format!(" · {}", label(reason)))
                        }
                        Checkbox::new(("legacy", i))
                            .label(text)
                            .disabled(row.reason.is_some())
                            .checked(row.checked)
                            .on_change(cx.listener(move |p, v, _, cx| {
                                p.plan.rows[i].checked = *v;
                                cx.notify()
                            }))
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("prev")
                            .label("‹")
                            .disabled(self.page == 0)
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.page = p.page.saturating_sub(1);
                                cx.notify()
                            })),
                    )
                    .child(format!("{}/{pages}", self.page + 1))
                    .child(
                        Button::new("next")
                            .label("›")
                            .disabled(self.page + 1 >= pages)
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.page = (p.page + 1).min(pages - 1);
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("legacy-apply")
                            .primary()
                            .label(label("legacy_import"))
                            .disabled(count == 0)
                            .on_click(cx.listener(|p, _, win, cx| {
                                let _ = p.owner.update(cx, |m, cx| match p.plan.apply(&p.before) {
                                    Ok(next) => m.commit_legacy(&p.before, next, true, win, cx),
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
