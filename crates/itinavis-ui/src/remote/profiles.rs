use super::*;
use gpui_kit::component::{
    IndexPath,
    select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
};
use itinavis_terminal::Scheme;
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

#[cfg(test)]
mod tests;

// Credentials and host trust belong to a connection attempt, never to this file.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    host: String,
    port: u16,
    user: String,
    private_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terminal_scheme: Option<String>,
}

type Profiles = BTreeMap<String, Profile>;

impl Profile {
    fn scheme(&self) -> Option<Scheme> {
        let key = self.terminal_scheme.as_deref()?;
        Scheme::ALL.into_iter().find(|s| s.key() == key)
    }

    fn same_connection(&self, other: &Self) -> bool {
        self.host == other.host
            && self.port == other.port
            && self.user == other.user
            && self.private_key == other.private_key
    }

    fn validate(&self) -> Result<(), &'static str> {
        if !itinavis_ssh::valid_host(&self.host) {
            return Err("ssh_invalid_host");
        }
        if self.port == 0 {
            return Err("ssh_invalid_port");
        }
        if self.user.trim().is_empty() || self.user.contains(char::is_control) {
            return Err("ssh_invalid_user");
        }
        Ok(())
    }
}

fn load(path: &Path) -> io::Result<Profiles> {
    let profiles = settings::read_json::<Profiles>(path)?;
    for (name, profile) in &profiles {
        if name.is_empty()
            || name != name.trim()
            || name.contains(char::is_control)
            || profile.validate().is_err()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(profiles)
}

fn write_profile(
    path: &Path,
    name: String,
    previous: Option<&Profile>,
    replacement: Option<Profile>,
) -> Result<Profiles, &'static str> {
    let mut profiles = load(path).map_err(|_| "ssh_read_error")?;
    if profiles.get(&name) != previous {
        return Err("ssh_conflict");
    }
    if let Some(profile) = replacement {
        profiles.insert(name, profile);
    } else {
        profiles.remove(&name);
    }
    settings::write_json(path, &profiles).map_err(|_| "ssh_write_error")?;
    Ok(profiles)
}

#[derive(Clone)]
struct SchemeChoice(Option<Scheme>);

impl SelectItem for SchemeChoice {
    type Value = Option<Scheme>;

    fn value(&self) -> &Self::Value {
        &self.0
    }

    fn title(&self) -> SharedString {
        label(self.0.map_or("ssh_scheme_default", Scheme::key)).into()
    }
}

pub(super) struct ConnectionForm {
    path: Option<PathBuf>,
    profiles: Profiles,
    picker: Entity<SelectState<SearchableVec<String>>>,
    scheme: Entity<SelectState<Vec<SchemeChoice>>>,
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    key: Entity<InputState>,
    password: Entity<InputState>,
    saving: bool,
    changed: bool,
    error: Option<&'static str>,
}

impl ConnectionForm {
    pub(super) fn open(
        path: io::Result<PathBuf>,
        owner: WeakEntity<Workspace>,
        tab: Option<tabs::TabId>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let form = cx.new(|cx| Self::new(path, window, cx));
        let view = form.clone();
        window.open_alert_dialog(cx, move |dialog, win, _| {
            let form = view.clone();
            let owner = owner.clone();
            dialog
                .confirm()
                .title(label("ssh_dialog"))
                .width(win.rem_size() * 33.)
                .button_props(buttons("login"))
                .child(form.clone())
                .on_cancel({
                    let form = form.clone();
                    move |_, _, cx| !form.read(cx).saving
                })
                .on_ok(move |_, win, cx| {
                    let Some((options, profile)) = form.update(cx, |f, cx| f.connection(cx)) else {
                        return false;
                    };
                    let scheme = form.read(cx).selected_scheme(cx);
                    let _ = owner.update(cx, |w, cx| {
                        w.start_connection(options, profile, scheme, tab, win, cx)
                    });
                    true
                })
        });
        form
    }

    fn new(path: io::Result<PathBuf>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| {
            SelectState::new(SearchableVec::new(Vec::<String>::new()), None, win, cx)
                .searchable(true)
        });
        cx.subscribe_in(
            &picker,
            win,
            |form, _, SelectEvent::Confirm(name), win, cx| {
                form.choose(name.as_ref(), win, cx);
            },
        )
        .detach();
        let scheme = cx.new(|cx| {
            let mut choices = vec![SchemeChoice(None)];
            choices.extend(Scheme::ALL.map(|s| SchemeChoice(Some(s))));
            SelectState::new(choices, Some(IndexPath::new(0)), win, cx)
        });
        cx.subscribe(&scheme, |form, _, _: &SelectEvent<_>, cx| {
            form.changed = true;
            cx.notify();
        })
        .detach();
        let host = cx.new(|cx| InputState::new(win, cx));
        let focus = host.clone();
        win.on_next_frame(move |win, cx| focus.update(cx, |input, cx| input.focus(win, cx)));
        let job = cx.background_spawn(async move {
            path.and_then(|path| load(&path).map(|profiles| (path, profiles)))
        });
        cx.spawn_in(win, async move |form, cx| {
            let result = job.await;
            let _ = form.update_in(cx, |form, win, cx| {
                match result {
                    Ok((path, profiles)) => {
                        form.path = Some(path);
                        form.set_profiles(profiles, None, win, cx);
                    }
                    Err(_) => form.error = Some("ssh_read_error"),
                }
                cx.notify();
            });
        })
        .detach();
        let form = Self {
            path: None,
            profiles: Profiles::new(),
            picker,
            scheme,
            name: cx.new(|cx| InputState::new(win, cx)),
            host,
            port: cx.new(|cx| InputState::new(win, cx).default_value("22")),
            user: cx.new(|cx| InputState::new(win, cx)),
            key: cx.new(|cx| InputState::new(win, cx)),
            password: cx.new(|cx| InputState::new(win, cx).masked(true)),
            saving: false,
            changed: false,
            error: None,
        };
        for field in [&form.name, &form.host, &form.port, &form.user, &form.key] {
            cx.subscribe(field, |form, _, event, cx| {
                if matches!(event, InputEvent::Change) && (!form.changed || form.error.is_some()) {
                    form.changed = true;
                    form.error =
                        (form.path.is_none() && form.error.is_some()).then_some("ssh_read_error");
                    cx.notify();
                }
            })
            .detach();
        }
        form
    }

    fn set_profiles(
        &mut self,
        profiles: Profiles,
        selected: Option<&String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names = profiles.keys().cloned().collect::<Vec<_>>();
        self.picker.update(cx, |picker, cx| {
            picker.set_items(SearchableVec::new(names), win, cx);
            if let Some(name) = selected {
                picker.set_selected_value(name, win, cx);
            }
        });
        self.profiles = profiles;
    }

    fn choose(&mut self, name: Option<&String>, win: &mut Window, cx: &mut Context<Self>) {
        let profile = name.and_then(|name| self.profiles.get(name));
        self.scheme.update(cx, |picker, cx| {
            picker.set_selected_value(&profile.and_then(Profile::scheme), win, cx)
        });
        let port = profile.map_or(22, |p| p.port).to_string();
        for (field, value) in [
            (&self.host, profile.map(|p| &p.host)),
            (&self.port, Some(&port)),
            (&self.user, profile.map(|p| &p.user)),
            (&self.key, profile.map(|p| &p.private_key)),
            (&self.name, name),
            (&self.password, None),
        ] {
            field.update(cx, |f, cx| {
                f.set_value(value.cloned().unwrap_or_default(), win, cx)
            });
        }
        let focus = if profile.is_some() {
            &self.password
        } else {
            &self.host
        };
        focus.update(cx, |f, cx| f.focus(win, cx));
        self.changed = false;
        self.error = None;
        cx.notify();
    }

    fn selected_scheme(&self, cx: &App) -> Option<Scheme> {
        self.scheme.read(cx).selected_value().copied().flatten()
    }

    fn profile(&mut self, cx: &mut Context<Self>) -> Option<Profile> {
        let profile = Profile {
            host: self.host.read(cx).value().trim().into(),
            port: self
                .port
                .read(cx)
                .value()
                .trim()
                .parse()
                .unwrap_or_default(),
            user: self.user.read(cx).value().trim().into(),
            private_key: self.key.read(cx).value().trim().into(),
            terminal_scheme: self.selected_scheme(cx).map(|s| s.key().to_owned()),
        };
        if let Err(message) = profile.validate() {
            self.error = Some(message);
            cx.notify();
            return None;
        }
        Some(profile)
    }

    fn connection(&mut self, cx: &mut Context<Self>) -> Option<(Options, Option<String>)> {
        if self.saving {
            return None;
        }
        let profile = self.profile(cx)?;
        let name = self
            .picker
            .read(cx)
            .selected_value()
            .filter(|name| {
                self.profiles
                    .get(*name)
                    .is_some_and(|p| p.same_connection(&profile))
            })
            .cloned();
        let options = Options {
            host: profile.host,
            port: profile.port,
            user: profile.user,
            password: self.password.read(cx).value().to_string(),
            private_key: (!profile.private_key.is_empty()).then(|| profile.private_key.into()),
            trusted_fingerprint: None,
        };
        Some((options, name))
    }

    fn save(&mut self, remove: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone().filter(|_| !self.saving) else {
            return;
        };
        let selected = self.picker.read(cx).selected_value().cloned();
        let replacement = if remove {
            if selected.is_none() {
                return;
            }
            None
        } else {
            let Some(profile) = self.profile(cx) else {
                return;
            };
            Some(profile)
        };
        let name = if let Some(selected) = selected {
            selected
        } else {
            let name = self.name.read(cx).value().trim().to_owned();
            if name.is_empty()
                || name.contains(char::is_control)
                || self.profiles.contains_key(&name)
            {
                self.error = Some("ssh_invalid_name");
                cx.notify();
                return;
            }
            name
        };
        self.error = None;
        self.saving = true;
        cx.notify();
        let previous = self.profiles.get(&name).cloned();
        let job = cx.background_spawn(async move {
            let result = write_profile(&path, name.clone(), previous.as_ref(), replacement);
            (result, name)
        });
        cx.spawn_in(win, async move |form, cx| {
            let (result, name) = job.await;
            let _ = form.update_in(cx, |form, win, cx| {
                form.saving = false;
                match result {
                    Err(message) => form.error = Some(message),
                    Ok(profiles) => {
                        form.set_profiles(profiles, (!remove).then_some(&name), win, cx);
                        form.changed = false;
                        if remove {
                            // Leave the non-secret fields intact so Save can undo removal.
                            form.password
                                .update(cx, |field, cx| field.set_value("", win, cx));
                            form.name.update(cx, |field, cx| field.focus(win, cx));
                        } else {
                            form.password.update(cx, |field, cx| field.focus(win, cx));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ConnectionForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.picker.read(cx).selected_value().is_some();
        let row = |key| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w_40().flex_shrink_0().child(label(key)))
        };
        let control = || div().flex_1().min_w_0();
        let input = |key: &'static str, field: &Entity<InputState>| {
            control().child(
                Input::new(field)
                    .id(key)
                    .small()
                    .aria_label(label(key))
                    .disabled(self.saving),
            )
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                row("ssh_profile")
                    .child(
                        control().child(
                            Select::new(&self.picker)
                                .id("ssh-profiles")
                                .small()
                                .accessibility_label(label("ssh_profile"))
                                .placeholder(label("ssh_quick"))
                                .disabled(self.profiles.is_empty() || self.saving),
                        ),
                    )
                    .when(selected, |row| {
                        row.child(
                            Button::new("ssh-new")
                                .small()
                                .label(label("ssh_new"))
                                .disabled(self.saving)
                                .on_click(cx.listener(|form, _, win, cx| {
                                    form.picker.update(cx, |picker, cx| {
                                        picker.set_selected_index(None, win, cx)
                                    });
                                    form.choose(None, win, cx);
                                })),
                        )
                    }),
            )
            .children(
                [
                    ("host", &self.host),
                    ("port", &self.port),
                    ("user", &self.user),
                    ("password", &self.password),
                    ("keyfile", &self.key),
                ]
                .map(|(key, field)| row(key).child(input(key, field))),
            )
            .child(
                row("ssh_scheme").child(
                    control().child(
                        Select::new(&self.scheme)
                            .id("ssh-scheme")
                            .small()
                            .accessibility_label(label("ssh_scheme"))
                            .disabled(self.saving),
                    ),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(!selected, |d| {
                        d.child(
                            control().child(row("ssh_name").child(input("ssh_name", &self.name))),
                        )
                    })
                    .when(selected, |d| {
                        d.justify_end().child(
                            Button::new("ssh-remove")
                                .small()
                                .ghost()
                                .label(label("ssh_remove"))
                                .disabled(self.saving)
                                .on_click(cx.listener(|form, _, win, cx| form.save(true, win, cx))),
                        )
                    })
                    .child(
                        Button::new("ssh-save")
                            .small()
                            .label(label(if selected { "ssh_update" } else { "ssh_save" }))
                            .loading(self.saving)
                            .disabled(
                                self.path.is_none() || self.saving || (selected && !self.changed),
                            )
                            .on_click(cx.listener(|form, _, win, cx| form.save(false, win, cx))),
                    ),
            )
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("ssh_no_secrets")),
            )
            .when_some(self.error, |d, key| {
                d.child(div().text_color(cx.theme().danger).child(label(key)))
            })
    }
}
