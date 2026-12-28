//! Management of SSH agent identities and reusable login records.
mod credentials;
mod editor;
use super::*;
pub(super) use credentials::{Account, Method, accounts};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use itinavis_ssh::AgentKey;
use itinavis_ui_components::DropdownMenu;
use zeroize::Zeroizing;

enum Entries {
    Agent(Vec<AgentKey>),
    Accounts(Vec<Account>),
}

struct AccessManager {
    entries: Entries,
    selected: Option<usize>,
    busy: bool,
    error: Option<&'static str>,
}

/// Menu actions hold a metadata snapshot, never the saved password itself.
#[derive(Clone, PartialEq)]
pub(crate) struct PasswordEntry(Account);

impl std::fmt::Debug for PasswordEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PasswordEntry")
    }
}

#[derive(Default)]
struct AccountRevision(u64);
impl Global for AccountRevision {}

impl PasswordEntry {
    pub(crate) fn revision(cx: &App) -> u64 {
        cx.try_global::<AccountRevision>().map_or(0, |r| r.0)
    }
    pub(crate) fn list() -> Vec<Self> {
        accounts()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.method == Method::Password)
            .map(Self)
            .collect()
    }
    pub(crate) fn title(&self) -> String {
        self.0.title.clone()
    }
    pub(crate) fn edit(&self, win: &mut Window, cx: &mut App) {
        // Save checks that the account is unchanged, even after reordering.
        let manager = cx.new(|_| AccessManager {
            entries: Entries::Accounts(vec![self.0.clone()]),
            selected: Some(0),
            busy: false,
            error: None,
        });
        manager.update(cx, |m, cx| m.change_password(win, cx));
    }
}

impl Workspace {
    pub(crate) fn password_choices(
        &self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<PopupMenu>> {
        let entries = PasswordEntry::list();
        if entries.is_empty() {
            return None;
        }
        Some(PopupMenu::build(win, cx, move |mut menu, _, _| {
            menu = menu.scrollable(true);
            for account in entries {
                menu = menu.item(
                    PopupMenuItem::new(account.title())
                        .icon(assets::IconName::KeyRound)
                        .on_click(move |_, win, cx| {
                            account.edit(win, cx);
                        }),
                );
            }
            menu
        }))
    }

    pub(crate) fn manage_agent_keys(&self, win: &mut Window, cx: &mut Context<Self>) {
        AccessManager::open(Entries::Agent(vec![]), win, cx);
    }
    pub(crate) fn manage_credentials(&self, win: &mut Window, cx: &mut Context<Self>) {
        AccessManager::open(Entries::Accounts(vec![]), win, cx);
    }
}

impl AccessManager {
    fn open(entries: Entries, win: &mut Window, cx: &mut App) {
        let title = if matches!(entries, Entries::Agent(_)) {
            "ssh.access.keys"
        } else {
            "ssh.access.accounts"
        };
        let view = cx.new(|cx| {
            let mut view = Self {
                entries,
                selected: None,
                busy: false,
                error: None,
            };
            view.refresh(cx);
            view
        });
        win.open_dialog(cx, move |d, _, _| {
            d.title(label(title)).width(px(720.)).child(view.clone())
        });
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        match &self.entries {
            Entries::Agent(_) => self.agent_job(itinavis_ssh::agent_keys, cx),
            Entries::Accounts(_) => self.accounts_result(accounts(), cx),
        }
    }

    fn accounts_result(&mut self, r: Result<Vec<Account>, &'static str>, cx: &mut Context<Self>) {
        match r {
            Ok(accounts) => {
                self.entries = Entries::Accounts(accounts);
                let revision = PasswordEntry::revision(cx);
                cx.set_global(AccountRevision(revision.wrapping_add(1)));
                self.selected = None;
                self.error = None;
            }
            Err(key) => self.error = Some(key),
        }
        cx.notify();
    }

    fn agent_job(
        &mut self,
        job: impl FnOnce() -> Result<Vec<AgentKey>, ConnectError> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let task = cx.background_spawn(async move { job() });
        cx.spawn(async move |owner, cx| {
            let result = task.await;
            let _ = owner.update(cx, |v, cx| {
                v.busy = false;
                v.selected = None;
                match result {
                    Ok(rows) => v.entries = Entries::Agent(rows),
                    Err(ConnectError::UnlockKey | ConnectError::KeyUnavailable) => {
                        v.error = Some("ssh.error.key")
                    }
                    Err(_) => v.error = Some("ssh.access.unavailable"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn add_key(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        key_picker::pick(win, cx, |v, path, win, cx| {
            let path = match path {
                Ok(p) => p,
                Err(e) => {
                    v.error = Some(e);
                    cx.notify();
                    return;
                }
            };
            let field = cx.new(|cx| InputState::new(win, cx).masked(true));
            let owner = cx.weak_entity();
            field.update(cx, |f, cx| f.focus(win, cx));
            win.open_alert_dialog(cx, move |d, _, _| {
                let (owner, path, field) = (owner.clone(), path.clone(), field.clone());
                d.confirm()
                    .title(label("ssh.access.add"))
                    .child(path.display().to_string())
                    .child(label("ssh.access.passphrase"))
                    .child(
                        Input::new(&field)
                            .id("agent-passphrase")
                            .aria_label(label("ssh.access.passphrase")),
                    )
                    .on_ok(move |_, win, cx| {
                        let passphrase = Zeroizing::new(field.read(cx).value().to_string());
                        field.update(cx, |f, cx| f.set_value("", win, cx));
                        let path = path.clone();
                        let _ = owner.update(cx, |v, cx| {
                            v.agent_job(move || itinavis_ssh::add_identity(&path, &passphrase), cx)
                        });
                        true
                    })
            });
        });
    }

    fn remove(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.selected else {
            return;
        };
        let (title, description, old) = match &self.entries {
            Entries::Agent(rows) => (
                "ssh.access.confirm_unload",
                rows[i].fingerprint.clone(),
                None,
            ),
            Entries::Accounts(rows) => (
                "ssh.access.confirm_delete",
                rows[i].title.clone(),
                Some(rows[i].clone()),
            ),
        };
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let (owner, description, old) = (owner.clone(), description.clone(), old.clone());
            d.confirm()
                .title(label(title))
                .child(description.clone())
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |v, cx| {
                        if let Some(a) = old.as_ref() {
                            v.accounts_result(credentials::save(Some(a), None), cx);
                        } else {
                            let fp = description.clone();
                            v.agent_job(move || itinavis_ssh::unload_identity(fp), cx);
                        }
                    });
                    true
                })
        });
    }
}

fn columns(values: [String; 3]) -> Div {
    div()
        .flex()
        .gap_2()
        .items_center()
        .w_full()
        .children(values.into_iter().enumerate().map(|(i, s)| {
            div()
                .min_w_0()
                .flex_1()
                .when(i == 2, |d| d.flex_grow(2.))
                .truncate()
                .child(s)
        }))
}

fn access_error(id: &'static str, key: &'static str, cx: &App) -> impl IntoElement {
    let message = label(key);
    div()
        .id(id)
        .role(Role::Alert)
        .test_support()
        .aria_label(message.clone())
        .text_color(cx.theme().danger)
        .child(message)
}

impl Render for AccessManager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agent = matches!(self.entries, Entries::Agent(_));
        let titles = if agent {
            [
                "ssh.access.kind",
                "ssh.access.comment",
                "ssh.access.fingerprint",
            ]
        } else {
            ["ssh.access.title", "ssh.user", "ssh.access.method"]
        };
        let rows: Vec<_> = match &self.entries {
            Entries::Agent(keys) => keys
                .iter()
                .map(|k| {
                    [
                        if k.certificate {
                            format!("{}-cert", k.algorithm)
                        } else {
                            k.algorithm.clone()
                        },
                        k.comment.clone(),
                        k.fingerprint.clone(),
                    ]
                })
                .collect(),
            Entries::Accounts(accounts) => accounts
                .iter()
                .map(|a| [a.title.clone(), a.user.clone(), label(a.method.label())])
                .collect(),
        };
        let can_remove = self.selected.is_some_and(|i| match &self.entries {
            Entries::Agent(keys) => !keys[i].certificate,
            Entries::Accounts(_) => true,
        });
        let password = matches!(&self.entries,Entries::Accounts(a) if self.selected.is_some_and(|i|a[i].method==Method::Password));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(
                div()
                    .px_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(columns(titles.map(label))),
            )
            .child(
                div()
                    .id("access-list")
                    .overflow_y_scroll()
                    .min_h(px(100.))
                    .max_h(px(305.))
                    .when(rows.is_empty() && self.error.is_none(), |d| {
                        let message = label(if self.busy {
                            "ssh.access.loading"
                        } else {
                            "ssh.access.empty"
                        });
                        d.child(
                            div()
                                .id("access-status")
                                .role(Role::Status)
                                .aria_label(message.clone())
                                .child(message),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(i, row)| {
                        let text = row.join(" · ");
                        Button::new(("access-row", i))
                            .w_full()
                            .small()
                            .ghost()
                            .selected(self.selected == Some(i))
                            .tooltip(text.clone())
                            .accessibility_label(text)
                            .child(columns(row))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.selected = Some(i);
                                cx.notify();
                            }))
                    })),
            )
            .when_some(self.error, |d, error| {
                d.child(access_error("access-error", error, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        Button::new("access-add")
                            .small()
                            .disabled(self.busy)
                            .label(label("ssh.access.add"))
                            .on_click(cx.listener(move |v, _, win, cx| {
                                if agent {
                                    v.add_key(win, cx)
                                } else {
                                    v.edit(None, win, cx)
                                }
                            })),
                    )
                    .when(!agent, |d| {
                        d.child(
                            Button::new("access-edit")
                                .small()
                                .disabled(self.selected.is_none())
                                .label(label("common.edit"))
                                .on_click(cx.listener(|v, _, win, cx| v.edit(v.selected, win, cx))),
                        )
                    })
                    .when(password, |d| {
                        d.child(
                            Button::new("access-password")
                                .small()
                                .label(label("ssh.access.change"))
                                .on_click(cx.listener(|v, _, win, cx| v.change_password(win, cx))),
                        )
                    })
                    .child(
                        Button::new("access-remove")
                            .small()
                            .disabled(!can_remove || self.busy)
                            .label(label(if agent {
                                "ssh.access.unload"
                            } else {
                                "ssh.access.remove"
                            }))
                            .on_click(cx.listener(|v, _, win, cx| v.remove(win, cx))),
                    )
                    .child(
                        Button::new("access-refresh")
                            .small()
                            .disabled(self.busy)
                            .label(label("common.refresh"))
                            .on_click(cx.listener(|v, _, _, cx| v.refresh(cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("access-close")
                            .small()
                            .label(label("ssh.access.close"))
                            .on_click(|_, win, cx| win.close_dialog(cx)),
                    ),
            )
    }
}
