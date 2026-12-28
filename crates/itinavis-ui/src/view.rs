use super::*;
use crate::controls::{Checkbox, Radio, RadioGroup};
use itinavis_files_ui::Navigation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WorkMode {
    #[default]
    Files,
    Ssh,
    Both,
    Local,
    LocalBoth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Environment {
    pub(super) mode: WorkMode,
    pub(super) navigation: Navigation,
    pub(super) dual: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    FirstRun,
    Current,
    Remember,
    Startup,
}

struct LayoutForm {
    choices: Environment,
    purpose: Purpose,
    remember: bool,
}

impl Render for LayoutForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = [
            WorkMode::Files,
            WorkMode::Ssh,
            WorkMode::Both,
            WorkMode::Local,
            WorkMode::LocalBoth,
        ];
        let navigation = [Navigation::Panels, Navigation::Tree, Navigation::Columns];
        let radio = |key| Radio::new(key).label(label(key));
        let group = |key| div().font_weight(FontWeight::SEMIBOLD).child(label(key));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(group("startup.use_question"))
            .child(
                RadioGroup::horizontal("work-mode")
                    .selected_index(modes[..3].iter().position(|&m| m == self.choices.mode))
                    .children(
                        [
                            "startup.mode.files",
                            "startup.mode.ssh",
                            "startup.mode.both",
                        ]
                        .map(radio),
                    )
                    .on_change(cx.listener(move |form, ix, _, cx| {
                        form.choices.mode = modes[*ix];
                        cx.notify();
                    })),
            )
            .child(
                RadioGroup::horizontal("local-mode")
                    .selected_index(modes[3..].iter().position(|&m| m == self.choices.mode))
                    .children(["startup.mode.local", "startup.mode.local_both"].map(radio))
                    .on_change(cx.listener(move |form, ix, _, cx| {
                        form.choices.mode = modes[3 + *ix];
                        cx.notify();
                    })),
            )
            .child(group("startup.navigation_question"))
            .child(
                RadioGroup::vertical("navigation-mode")
                    .selected_index(
                        navigation
                            .iter()
                            .position(|&m| m == self.choices.navigation),
                    )
                    .children(
                        [
                            "navigation.mode.panels",
                            "navigation.mode.tree",
                            "navigation.mode.columns",
                        ]
                        .map(radio),
                    )
                    .on_change(cx.listener(move |form, ix, _, cx| {
                        form.choices.navigation = navigation[*ix];
                        form.choices.dual = form.choices.navigation == Navigation::Panels;
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("two-panes")
                    .checked(self.choices.dual)
                    .label(label("pane.two_panes"))
                    .on_change(cx.listener(|form, checked, _, cx| {
                        form.choices.dual = *checked;
                        cx.notify();
                    })),
            )
            .when(self.purpose == Purpose::Current, |d| {
                d.child(
                    Checkbox::new("remember-view")
                        .checked(self.remember)
                        .label(label("layout.remember"))
                        .on_change(cx.listener(|form, checked, _, cx| {
                            form.remember = *checked;
                            cx.notify();
                        })),
                )
            })
            .child(div().text_color(cx.theme().muted_foreground).child(label(
                if self.purpose == Purpose::Startup {
                    "layout.launch_hint"
                } else if self.purpose == Purpose::FirstRun {
                    "layout.change_hint"
                } else {
                    "layout.switch_hint"
                },
            )))
    }
}

impl Workspace {
    pub(super) fn startup(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = startup::server() {
            self.open_saved_profile(id, win, cx);
            return;
        }
        if startup::explicit_folder() {
            return;
        }
        if self.settings.ask_at_start && !self.files.is_empty() {
            self.environment_dialog(Purpose::FirstRun, win, cx);
        } else if Self::quick_at_startup() && menus::Item::QuickConnect.available() {
            self.quick_connect(win, cx);
        } else if self.files.is_empty() {
            return;
        } else if !self.restored
            && let Some(id) = self.settings.startup_profile
        {
            self.open_saved_profile(id, win, cx);
        } else if !self.restored && matches!(self.mode, WorkMode::Local | WorkMode::LocalBoth) {
            self.start_local_terminal(self.mode == WorkMode::LocalBoth, win, cx);
        }
    }

    pub(super) fn environment_dialog(
        &self,
        purpose: Purpose,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = if matches!(purpose, Purpose::Current | Purpose::Remember) {
            Environment {
                mode: self.mode,
                navigation: self.active_pane(cx).navigation(),
                dual: !self.solo && self.groups.len() > 1,
            }
        } else {
            self.settings.startup
        };
        let (title, ok) = match purpose {
            Purpose::FirstRun => ("startup.first_run", "common.start"),
            Purpose::Current => ("layout.workspace", "common.apply"),
            Purpose::Remember => ("layout.remember", "layout.save"),
            Purpose::Startup => ("startup.view", "layout.save"),
        };
        let form = cx.new(|_| LayoutForm {
            choices,
            purpose,
            remember: purpose != Purpose::Current,
        });
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, win, _| {
            let form = form.clone();
            let owner = owner.clone();
            dialog
                .confirm()
                .width(win.rem_size() * 32.)
                .title(label(title))
                .child(form.clone())
                .when(purpose == Purpose::Startup, |d| {
                    let owner = owner.clone();
                    d.child(
                        Button::new("startup-presets")
                            .ghost()
                            .icon(assets::IconName::FolderOpen)
                            .label(label("startup.preferences"))
                            .on_click(move |_, win, cx| {
                                let owner = owner.clone();
                                win.close_dialog(cx);
                                win.defer(cx, move |win, cx| {
                                    let _ = owner.update(cx, |w, cx| w.startup_settings(win, cx));
                                });
                            }),
                    )
                })
                .footer(commands::buttons(ok))
                .on_ok(move |_, win, cx| {
                    let choices = form.read(cx).choices;
                    if form.read(cx).remember {
                        let _ = owner.update(cx, |w, cx| {
                            w.settings.startup = choices;
                            if purpose != Purpose::FirstRun {
                                w.settings.ask_at_start = false;
                                w.settings.startup_profile = None;
                                w.settings.startup_folders.mode = startup::FolderMode::Current;
                                w.settings.restore_layout = purpose != Purpose::Startup;
                            }
                            if purpose != Purpose::Startup {
                                w.layout_startup = choices;
                            }
                            w.settings.configured = true;
                            w.save_settings(cx);
                        });
                    }
                    if purpose != Purpose::Startup {
                        let owner = owner.clone();
                        // Let the dialog release focus before activating a pane or opening SSH.
                        win.defer(cx, move |win, cx| {
                            let _ = owner.update(cx, |w, cx| w.apply_environment(choices, win, cx));
                        });
                    }
                    true
                })
        });
    }

    fn apply_environment(
        &mut self,
        choices: Environment,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_preview();
        self.dismiss_operations();
        self.mode = choices.mode;
        if matches!(self.mode, WorkMode::Local | WorkMode::LocalBoth) {
            self.update_pane(cx, |p, cx| p.set_navigation(choices.navigation, cx));
            self.expanded = false;
            self.start_local_terminal(self.mode == WorkMode::LocalBoth, win, cx);
            cx.notify();
            return;
        }
        let mut needs_connection = false;
        if matches!(self.mode, WorkMode::Ssh | WorkMode::Both) {
            let current = &self.files[&self.active];
            let session = current.session.as_ref();
            let target = std::iter::once(self.active)
                .chain(self.recent.iter().rev().copied())
                .find(|id| {
                    self.files.get(id).is_some_and(|s| {
                        s.session.is_some()
                            && session.is_none_or(|live| s.belongs_to(live))
                            && s.attempt.is_none()
                            && s.shell
                                .as_ref()
                                .is_some_and(|shell| shell.read(cx).running())
                    })
                });
            if let Some(id) = target {
                self.activate(id, cx);
            } else {
                needs_connection = true;
            }
        }
        // A terminal tab has a placeholder pane. Switching the layout should
        // reveal its actual folder, never split or duplicate the placeholder.
        if !needs_connection
            && self.files[&self.active].terminal_tab
            && self.shell().is_some_and(|shell| shell.read(cx).has_files())
            && matches!(self.mode, WorkMode::Files | WorkMode::Both)
        {
            if self.mode == WorkMode::Both {
                self.show_files_and_terminal(self.active, win, cx);
            } else {
                self.focus_files(self.active, win, cx);
            }
            if !self.files[&self.active].terminal_tab {
                self.update_pane(cx, |p, cx| p.set_navigation(choices.navigation, cx));
                self.solo = self.mode == WorkMode::Files && !choices.dual && self.groups.len() > 1;
            }
            cx.notify();
            return;
        }
        self.update_pane(cx, |p, cx| p.set_navigation(choices.navigation, cx));
        if choices.dual
            && self.groups.len() == 1
            && !needs_connection
            && !self.files[&self.active].terminal_tab
        {
            let active = self.active;
            self.split(SplitAxis::Columns, win, cx);
            self.activate(active, cx);
        }
        // A temporary single-pane view must not close other sessions or discard their selection.
        self.solo = !choices.dual && (self.groups.len() > 1 || needs_connection);
        self.expanded = self.mode == WorkMode::Ssh && !needs_connection;
        if self.expanded {
            self.focus_command(win, cx);
        } else {
            win.focus(&self.focus, cx);
            if needs_connection {
                self.connect_dialog(win, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn colors_dialog(&self, win: &mut Window, cx: &mut Context<Self>) {
        let shell = self.shell();
        use terminal::design::{self, Design, Scope};
        let current = shell.as_ref().map_or_else(
            || Design::application(&self.settings),
            |s| s.read(cx).design(),
        );
        let scope = if shell.is_some() {
            Scope::Tab
        } else {
            Scope::Application
        };
        let owner = cx.weak_entity();
        design::open(
            current,
            &self.settings,
            scope,
            win,
            cx,
            move |design, profiles, remember, _, cx| {
                let _ = owner.update(cx, |w, cx| {
                    if remember || w.settings.terminal_profiles != profiles {
                        if remember {
                            design.apply(&mut w.settings);
                        }
                        w.settings.terminal_profiles = profiles;
                        w.save_settings(cx);
                    }
                    if let Some(shell) = &shell {
                        shell.update(cx, |s, cx| s.apply_design(&design, cx));
                    }
                });
            },
        );
    }
}
