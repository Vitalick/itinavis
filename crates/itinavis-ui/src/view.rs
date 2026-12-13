use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    menu::{DropdownMenu, PopupMenuItem},
    radio::{Radio, RadioGroup},
};
use itinavis_files_ui::Navigation;
use itinavis_terminal::Scheme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WorkMode {
    #[default]
    Files,
    Ssh,
    Both,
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
    Startup,
}

struct LayoutForm {
    choices: Environment,
    purpose: Purpose,
    remember: bool,
}

impl Render for LayoutForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = [WorkMode::Files, WorkMode::Ssh, WorkMode::Both];
        let navigation = [Navigation::Panels, Navigation::Tree, Navigation::Columns];
        let radio = |key| Radio::new(key).label(label(key));
        let group = |key| div().font_weight(FontWeight::SEMIBOLD).child(label(key));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(group("use_question"))
            .child(
                RadioGroup::horizontal("work-mode")
                    .selected_index(modes.iter().position(|&m| m == self.choices.mode))
                    .children(["mode_files", "mode_ssh", "mode_both"].map(radio))
                    .on_change(cx.listener(move |form, ix, _, cx| {
                        form.choices.mode = modes[*ix];
                        cx.notify();
                    })),
            )
            .child(group("navigation_question"))
            .child(
                RadioGroup::vertical("navigation-mode")
                    .selected_index(
                        navigation
                            .iter()
                            .position(|&m| m == self.choices.navigation),
                    )
                    .children(["nav_panels", "nav_tree", "nav_columns"].map(radio))
                    .on_change(cx.listener(move |form, ix, _, cx| {
                        form.choices.navigation = navigation[*ix];
                        form.choices.dual = form.choices.navigation == Navigation::Panels;
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("two-panes")
                    .checked(self.choices.dual)
                    .label(label("two_panes"))
                    .on_change(cx.listener(|form, checked, _, cx| {
                        form.choices.dual = *checked;
                        cx.notify();
                    })),
            )
            .when(self.purpose == Purpose::Current, |d| {
                d.child(
                    Checkbox::new("remember-view")
                        .checked(self.remember)
                        .label(label("remember_view"))
                        .on_change(cx.listener(|form, checked, _, cx| {
                            form.remember = *checked;
                            cx.notify();
                        })),
                )
            })
            .child(div().text_color(cx.theme().muted_foreground).child(label(
                if self.purpose == Purpose::Startup {
                    "next_launch_hint"
                } else if self.purpose == Purpose::FirstRun {
                    "change_view_hint"
                } else {
                    "switch_view_hint"
                },
            )))
    }
}

struct ColorsForm {
    scheme: Scheme,
    has_session: bool,
    remember: bool,
}

impl Render for ColorsForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(terminal::preview(self.scheme, cx))
            .child(
                RadioGroup::vertical("terminal-schemes")
                    .selected_index(Scheme::ALL.iter().position(|&s| s == self.scheme))
                    .children(Scheme::ALL.map(|s| Radio::new(s.key()).label(label(s.key()))))
                    .on_change(cx.listener(|form, ix, _, cx| {
                        form.scheme = Scheme::ALL[*ix];
                        cx.notify();
                    })),
            )
            .when(self.has_session, |d| {
                d.child(
                    Checkbox::new("remember-scheme")
                        .checked(self.remember)
                        .label(label("remember_colors"))
                        .on_change(cx.listener(|form, checked, _, cx| {
                            form.remember = *checked;
                            cx.notify();
                        })),
                )
            })
            .when(!self.has_session, |d| {
                d.child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("new_session_colors")),
                )
            })
    }
}

impl Workspace {
    pub(super) fn files_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let rename = self.active_pane(cx).has_single_selection();
        Button::new("files-menu")
            .small()
            .ghost()
            .label(label("files"))
            .icon(IconName::ChevronDown)
            .dropdown_menu(move |menu, _, _| {
                let edit = owner.clone();
                let reload = owner.clone();
                menu.item(
                    PopupMenuItem::new(format!("{}    F2", label("rename_entry")))
                        .disabled(!rename)
                        .on_click(move |_, win, cx| {
                            let _ =
                                edit.update(cx, |w, cx| w.path_dialog(PathAction::Rename, win, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new(format!("{}    Ctrl+R", label("refresh"))).on_click(
                        move |_, _, cx| {
                            let _ = reload.update(cx, |w, cx| w.update_pane(cx, FilePane::reload));
                        },
                    ),
                )
            })
    }

    pub(super) fn view_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let options = self.settings.pane_options(self.group(self.active));
        let folder = self
            .active_pane(cx)
            .current()
            .is_some_and(|e| e.kind == itinavis_files::Kind::Folder);
        Button::new("view-menu")
            .small()
            .ghost()
            .label(label("view"))
            .icon(IconName::ChevronDown)
            .dropdown_menu(move |menu, _, _| {
                let change = owner.clone();
                let startup = owner.clone();
                let colors = owner.clone();
                let measure = owner.clone();
                let brackets = owner.clone();
                let hidden = owner.clone();
                menu.item(
                    PopupMenuItem::new(label("view_current")).on_click(move |_, win, cx| {
                        let _ = change
                            .update(cx, |w, cx| w.environment_dialog(Purpose::Current, win, cx));
                    }),
                )
                .item(
                    PopupMenuItem::new(label("view_startup")).on_click(move |_, win, cx| {
                        let _ = startup
                            .update(cx, |w, cx| w.environment_dialog(Purpose::Startup, win, cx));
                    }),
                )
                .item(
                    PopupMenuItem::new(label("view_colors")).on_click(move |_, win, cx| {
                        let _ = colors.update(cx, |w, cx| w.colors_dialog(win, cx));
                    }),
                )
                .separator()
                .item(
                    PopupMenuItem::new(label("brackets"))
                        .checked(options.brackets)
                        .on_click(move |_, _, cx| {
                            let _ = brackets.update(cx, |w, cx| {
                                let options = w.settings.pane_options_mut(w.group(w.active));
                                options.brackets = !options.brackets;
                                w.apply_options(cx);
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new(label("show_hidden"))
                        .checked(options.show_hidden)
                        .on_click(move |_, _, cx| {
                            let _ = hidden.update(cx, |w, cx| {
                                let options = w.settings.pane_options_mut(w.group(w.active));
                                options.show_hidden = !options.show_hidden;
                                w.apply_options(cx);
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new(label("measure"))
                        .disabled(!folder)
                        .on_click(move |_, _, cx| {
                            let _ =
                                measure.update(cx, |w, cx| w.update_pane(cx, FilePane::measure));
                        }),
                )
            })
    }

    pub(super) fn startup(&self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.configured {
            self.environment_dialog(Purpose::FirstRun, win, cx);
        } else if self.mode != WorkMode::Files {
            self.connect_dialog(win, cx);
        }
    }

    pub(super) fn environment_dialog(
        &self,
        purpose: Purpose,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = if purpose == Purpose::Current {
            Environment {
                mode: self.mode,
                navigation: self.active_pane(cx).navigation(),
                dual: !self.solo && self.groups.len() > 1,
            }
        } else {
            self.settings.startup
        };
        let (title, ok) = match purpose {
            Purpose::FirstRun => ("first_run", "start"),
            Purpose::Current => ("workspace_view", "apply"),
            Purpose::Startup => ("startup_view", "save_view"),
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
                .button_props(commands::buttons(ok))
                .on_ok(move |_, win, cx| {
                    let choices = form.read(cx).choices;
                    if form.read(cx).remember {
                        let _ = owner.update(cx, |w, cx| {
                            w.settings.startup = choices;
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
        if self.mode != WorkMode::Files
            && self.shell().is_none()
            && let Some((&id, _)) = self.files.iter().find(|(_, slot)| slot.shell.is_some())
        {
            self.activate(id, cx);
        }
        self.update_pane(cx, |p, cx| p.set_navigation(choices.navigation, cx));
        let needs_connection = self.mode != WorkMode::Files && self.shell().is_none();
        if choices.dual && self.groups.len() == 1 && !needs_connection {
            let active = self.active;
            self.split(SplitAxis::Columns, win, cx);
            self.activate(active, cx);
        }
        // A temporary single-pane view must not close other sessions or discard their selection.
        self.solo = !choices.dual && (self.groups.len() > 1 || needs_connection);
        self.expanded = self.mode == WorkMode::Ssh && self.shell().is_some();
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
        let scheme = shell
            .as_ref()
            .map_or(self.settings.scheme, |s| s.read(cx).scheme());
        let form = cx.new(|_| ColorsForm {
            scheme,
            has_session: shell.is_some(),
            remember: shell.is_none(),
        });
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let form = form.clone();
            let shell = shell.clone();
            let owner = owner.clone();
            dialog
                .confirm()
                .title(label("terminal_colors"))
                .child(form.clone())
                .button_props(commands::buttons("apply"))
                .on_ok(move |_, _, cx| {
                    let scheme = form.read(cx).scheme;
                    if form.read(cx).remember {
                        let _ = owner.update(cx, |w, cx| {
                            w.settings.scheme = scheme;
                            w.save_settings(cx);
                        });
                    }
                    if let Some(shell) = &shell {
                        shell.update(cx, |s, cx| s.set_scheme(scheme, cx));
                    }
                    true
                })
        });
    }
}
