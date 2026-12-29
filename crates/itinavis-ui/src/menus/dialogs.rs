use super::{bars::Launcher, *};
use gpui_kit::component::{label::Label, scroll::ScrollableElement};

fn render_about_repository(cx: &App) -> Div {
    let url = updates::repository_url();
    div()
        .flex()
        .flex_col()
        .items_start()
        .pb_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            Button::new("about-repository")
                .link()
                .compact()
                .icon(assets::IconName::Github)
                .label(label("menu.about_repository"))
                .tooltip(url.clone())
                .on_click(move |_, _, cx| cx.open_url(&url)),
        )
}

fn handbook(language: &str) -> &'static str {
    macro_rules! edition {
        ($suffix:literal) => {
            concat!(
                include_str!(concat!("../../../../docs/USER_GUIDE", $suffix, ".md")),
                "\n\n",
                include_str!(concat!("../../../../docs/BUILD", $suffix, ".md")),
                "\n\n",
                include_str!(concat!("../../../../PLUGINS", $suffix, ".md")),
                "\n\n",
                include_str!("../../../../ROADMAP.md"),
                "\n\n",
                include_str!(concat!("../../../itinavis-cli/README", $suffix, ".md")),
                "\n\n",
                include_str!(concat!("../../../../README", $suffix, ".md"))
            )
        };
    }
    match language {
        "ru" => edition!(".ru"),
        "zh-CN" | "zh" => edition!(".zh"),
        _ => edition!(""),
    }
}

impl Workspace {
    pub(super) fn mask_dialog(&self, cmd: Item, win: &mut Window, cx: &mut Context<Self>) {
        let pane = self.files[&self.active].pane.clone();
        let mask = cx.new(|cx| InputState::new(win, cx).default_value("*"));
        let focus = mask.clone();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let pane = pane.clone();
            let mask = mask.clone();
            dialog
                .confirm()
                .title(label(cmd.label()))
                .footer(commands::buttons("common.apply"))
                .child(
                    Input::new(&mask)
                        .cleanable(true)
                        .id("selection-mask")
                        .aria_label(label("filter.title")),
                )
                .on_ok(move |_, _, cx| {
                    let value = mask.read(cx).value();
                    if value.is_empty() {
                        return false;
                    }
                    pane.update(cx, |p, cx| {
                        p.mark_mask(value.as_str(), cmd == Item::MarkMask, cx)
                    });
                    true
                })
        });
        win.on_next_frame(move |win, cx| {
            focus.update(cx, |field, cx| {
                field.focus(win, cx);
                field.select_all(win, cx);
            })
        });
    }

    pub(super) fn help_dialog(&self, cmd: Item, win: &mut Window, cx: &mut Context<Self>) {
        if matches!(cmd, Item::Handbook | Item::Diagnostics) {
            use gpui_kit::component::input::TextareaState;
            use itinavis_ui_components::Textarea;
            let text = if cmd == Item::Handbook {
                handbook(self.settings.language).to_owned()
            } else {
                // Allow list only. No command lines, environment, paths, identities, or user content.
                serde_json::json!({
                    "version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
                    "debug":cfg!(debug_assertions),"language":self.settings.language,
                    "custom_workspace":itinavis_config::workspace().is_some(),"panes":self.groups.len(),
                    "tabs":self.files.len(),"terminals":self.files.values().filter(|s|s.shell.is_some()).count(),
                    "connections":self.files.values().filter(|s|s.session.is_some()).count(),
                    "profile_read_error":self.settings.read_error.is_some(),
                }).to_string()
            };
            let body = cx.new(|cx| {
                TextareaState::new(win, cx)
                    .rows(if cmd == Item::Diagnostics { 5 } else { 14 })
                    .default_value(text.clone())
            });
            let diagnostics =
                (cmd == Item::Diagnostics).then(terminal::ssh_log::recent_disconnects);
            win.open_dialog(cx, move |dialog, win, cx| {
                let report = text.clone();
                dialog
                    .title(label(cmd.label()))
                    .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 54.))
                    .child(
                        Textarea::new(&body)
                            .aria_label(label(cmd.label()))
                            .readonly(true),
                    )
                    .child(
                        Button::new("copy-help")
                            .label(label("common.copy"))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(report.clone()))
                            }),
                    )
                    .children(diagnostics.as_ref().and_then(|render| render(cx)))
            });
            return;
        }
        let legacy = self.settings.legacy_pane_keys;
        win.open_dialog(cx, move |dialog, win, cx| {
            let dialog = dialog
                .title(label(cmd.label()))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 38.));
            if cmd == Item::About {
                return dialog
                    .child(
                        Label::new(concat!("Itinavis ", env!("CARGO_PKG_VERSION")))
                            .id("about-version"),
                    )
                    .child(Label::new(label("menu.about_text")))
                    .child(render_about_repository(cx))
                    .child(updates::render_about_updates(win, cx));
            }
            let mut rows = div()
                .max_h(win.viewport_size().height * 0.60)
                .overflow_y_scrollbar()
                .text_sm();
            let heading = |key| {
                div()
                    .py_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label(key))
            };
            let mut shown = Vec::new();
            for menu in MENUS {
                let mut first = true;
                for item in menu.items() {
                    let shortcut = item.shortcut(legacy);
                    if shortcut.is_empty() || !item.available() || shown.contains(&item) {
                        continue;
                    }
                    if first {
                        rows = rows.child(heading(menu.title));
                        first = false;
                    }
                    shown.push(item);
                    rows = rows.child(shortcut_row(item.menu_title(), shortcut, cx));
                }
            }
            rows = rows.child(heading("menu.commands.extra_keys"));
            let mac = cx.platform_info().is_mac();
            if enabled(Plugin::Terminal) {
                for (key, binding) in [
                    ("terminal.history.find", Shell::find_shortcut(mac)),
                    ("terminal.shell.files", Shell::files_shortcut(mac)),
                    (
                        "menu.commands.terminal_tabs",
                        if mac { "Ctrl+Tab" } else { "Ctrl+Shift+Tab" },
                    ),
                    ("menu.commands.terminal_pane", "Shift+Tab"),
                ] {
                    rows = rows.child(shortcut_row(label(key), binding, cx));
                }
            }
            for (key, binding, command) in [
                ("menu.items.rename", "Shift+F6", Some(Item::Rename)),
                ("search.files", "Alt+F7", Some(Item::Search)),
                ("common.find", "Ctrl+F", Some(Item::FindText)),
                ("editor.search.replace", "Ctrl+R", Some(Item::ReplaceText)),
                ("selection.right_menu", "Menu / Shift+F10", Some(Item::Open)),
                ("menu.items.delete", "Delete", Some(Item::Delete)),
                ("drives.choose", "Alt+F1 / Alt+F2", Some(Item::Drive)),
                ("settings.tabs.switch", "Ctrl+Tab / Ctrl+Shift+Tab", None),
                ("pane.next", "Tab", None),
                ("menu.items.activate", "Alt / F10", None),
            ] {
                if key == "menu.items.activate" && cx.platform_info().is_mac() {
                    continue;
                }
                if command.is_none_or(Item::available) {
                    rows = rows.child(shortcut_row(label(key), binding, cx));
                }
            }
            dialog.child(rows)
        });
    }

    pub(super) fn launch_dialog(
        &self,
        edit: Option<usize>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let commands = self.settings.bars.commands.clone();
        if edit.is_some() && !commands.is_empty() {
            let owner = cx.weak_entity();
            win.open_dialog(cx, move |dialog, win, _| {
                let mut rows = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .max_h(win.viewport_size().height * 0.55)
                    .overflow_y_scrollbar();
                for (i, action) in commands.iter().enumerate() {
                    let edit = owner.clone();
                    let remove = owner.clone();
                    let name = action.name.clone();
                    rows = rows.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().min_w_0().flex_1().truncate().child(name))
                            .child(
                                Button::new(("edit-run", i))
                                    .small()
                                    .label(label("common.edit"))
                                    .on_click(move |_, win, cx| {
                                        win.close_dialog(cx);
                                        let _ = edit
                                            .update(cx, |w, cx| w.edit_launcher(Some(i), win, cx));
                                    }),
                            )
                            .child(
                                Button::new(("remove-run", i))
                                    .small()
                                    .label(label("menu.remove_action"))
                                    .on_click(move |_, win, cx| {
                                        let _ = remove.update(cx, |w, cx| {
                                            let mut next = w.settings.clone();
                                            if i < next.bars.commands.len() {
                                                next.bars.commands.remove(i);
                                                if w.store_launchers(next, cx) {
                                                    win.close_dialog(cx);
                                                }
                                            }
                                        });
                                    }),
                            ),
                    );
                }
                dialog.title(label("menu.commands.manage")).child(rows)
            });
        } else {
            self.edit_launcher(None, win, cx);
        }
    }

    fn store_launchers(&mut self, settings: Settings, cx: &mut Context<Self>) -> bool {
        if let Err(e) = settings.save() {
            self.settings_error = Some(e.to_string());
            cx.notify();
            return false;
        }
        self.settings = settings;
        self.settings_error = None;
        cx.notify();
        true
    }

    fn edit_launcher(&self, index: Option<usize>, win: &mut Window, cx: &mut Context<Self>) {
        let old = index.and_then(|i| self.settings.bars.commands.get(i));
        let name = cx.new(|cx| {
            InputState::new(win, cx).default_value(old.map(|a| a.name.clone()).unwrap_or_default())
        });
        let body = cx.new(|cx| {
            InputState::new(win, cx)
                .default_value(old.map(|a| a.command.clone()).unwrap_or_default())
        });
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let name = name.clone();
            let body = body.clone();
            dialog
                .confirm()
                .title(label("menu.commands.add_command"))
                .description(label("menu.launch_help"))
                .footer(commands::buttons("common.apply"))
                .child(label("columns.name"))
                .child(
                    Input::new(&name)
                        .id("launcher-name")
                        .aria_label(label("columns.name")),
                )
                .child(label("command.title"))
                .child(
                    Input::new(&body)
                        .id("launcher-command")
                        .aria_label(label("command.title")),
                )
                .on_ok(move |_, _, cx| {
                    let name = name.read(cx).value().trim().to_owned();
                    let command = body.read(cx).value().trim().to_owned();
                    if name.is_empty() || command.is_empty() {
                        return false;
                    }
                    owner
                        .update(cx, |w, cx| {
                            let mut next = w.settings.clone();
                            let action = Launcher { name, command };
                            if let Some(i) = index {
                                let Some(old) = next.bars.commands.get_mut(i) else {
                                    return false;
                                };
                                *old = action;
                            } else {
                                next.bars.commands.push(action);
                            }
                            w.store_launchers(next, cx)
                        })
                        .unwrap_or(false)
                })
        });
    }

    pub(super) fn confirm_run(&self, action: Launcher, win: &mut Window, cx: &mut Context<Self>) {
        let pane = self.active_pane(cx);
        if pane.folder().source.is_remote() || !pane.ready() {
            return;
        }
        let path = pane.folder().path.clone();
        let id = self.active;
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let path = path.clone();
            let text = action.command.clone();
            dialog
                .confirm()
                .title(action.name.clone())
                .footer(commands::buttons("menu.run_action"))
                .description(format!("{}\n{}", path.display(), text))
                .on_ok(move |_, _, cx| {
                    owner
                        .update(cx, |w, cx| {
                            w.active == id
                                && w.active_pane(cx).folder().path == path
                                && w.run_command(&text, cx)
                        })
                        .unwrap_or(false)
                })
        });
    }
}
fn shortcut_row(name: String, shortcut: &'static str, cx: &App) -> Div {
    div()
        .flex()
        .justify_between()
        .gap_2()
        .py_1()
        .child(name)
        .child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child(itinavis::shortcut(shortcut)),
        )
}

#[cfg(test)]
mod tests {
    use super::handbook;

    #[test]
    fn handbook_follows_the_interface_language() {
        for (language, title) in [
            ("en", "# Itinavis user guide"),
            ("ru", "# Руководство пользователя Itinavis"),
            ("zh-CN", "# Itinavis 用户指南"),
        ] {
            let text = handbook(language);
            assert!(text.contains(title));
            assert!(text.contains(include_str!("../../../../ROADMAP.md")));
        }
    }
}
