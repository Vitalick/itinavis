use super::*;
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_ui_components::DropdownMenu;

fn reason(n: Reason) -> String {
    label(match n {
        Reason::Unknown => "import.unknown",
        Reason::Ignored => "import.ignored",
        Reason::Invalid => "import.invalid",
        Reason::Partial => "import.partial",
        Reason::Redirect => "import.external",
        Reason::Resolution => "import.resolution",
    })
}

fn sample(settings: &Settings, group: PaneId, side: usize, cx: &App) -> Div {
    let options = settings.pane_options(group);
    let columns = settings.columns_for(group);
    let colors = if cx.theme().is_dark() {
        columns.dark
    } else {
        columns.light
    };
    let (cursor_text, cursor_bg) = colors.row_colors(true, false, cx);
    let (mark_text, mark_bg) = colors.row_colors(false, true, cx);
    let mut name = label("import.folder");
    if options.brackets {
        name = format!("[{name}]");
    }
    if options.trailing_separator {
        name.push(std::path::MAIN_SEPARATOR);
    }
    let drive = if side == 0 { "C:" } else { "D:" };
    let file = if columns.local.brief {
        "Заметки.txt"
    } else {
        "Заметки.txt     42 KB"
    };
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .border_1()
        .rounded_md()
        .border_color(cx.theme().border)
        .when_some(colors.foreground, |d, c| d.text_color(rgb(c)))
        .when_some(colors.background, |d, c| d.bg(rgb(c)))
        .when_some(columns.font_family, |d, f| d.font_family(f))
        .when_some(columns.font_size, |d, s| d.text_size(px(s as f32)))
        .when(options.drive_bar, |d| {
            d.child(
                div()
                    .px_2()
                    .bg(cx.theme().muted)
                    .text_color(cx.theme().foreground)
                    .child("C:      D:"),
            )
        })
        .when(options.show_path, |d| {
            d.child(
                div()
                    .px_2()
                    .child(format!(r"{drive}\{}", label("import.folder"))),
            )
        })
        .child(
            div()
                .px_2()
                .bg(cx.theme().accent)
                .when_some(cursor_bg, |d, c| d.bg(c))
                .when_some(colors.cursor.filter(|_| !colors.inverse_cursor), |d, c| {
                    d.border_1().border_color(rgb(c))
                })
                .when_some(cursor_text, |d, c| d.text_color(c))
                .child("[..]"),
        )
        .child(div().px_2().child(name))
        .child(
            div()
                .px_2()
                .when_some(mark_bg, |d, c| d.bg(c))
                .when_some(mark_text, |d, c| d.text_color(c))
                .child(file),
        )
        .when(options.show_hidden, |d| {
            d.child(
                div()
                    .px_2()
                    .when(options.selection.dim_hidden, |d| d.opacity(0.55))
                    .child("desktop.ini"),
            )
        })
}
impl Wizard {
    fn report(&self, profile: &Profile, preview: &Preview, cx: &Context<Self>) -> Div {
        let sections = profile
            .settings
            .iter()
            .map(|r| &r.section)
            .collect::<BTreeSet<_>>();
        let mut toggles = div().flex().flex_wrap().gap_3();
        for (i, key) in sections.into_iter().enumerate() {
            let key = key.clone();
            toggles = toggles.child(
                Checkbox::new(("import-section", i))
                    .label(format!("[{key}]"))
                    .checked(self.selected.contains(&key))
                    .on_change(cx.listener(move |s, value, _, cx| {
                        if *value {
                            s.selected.insert(key.clone());
                        } else {
                            s.selected.remove(&key);
                        }
                        s.rebuild(cx);
                    })),
            );
        }
        let missing = profile.settings.iter().find_map(|r| {
            if let itinavis_import::Change::Font(name) = &r.change
                && self.selected.contains(&r.section)
                && !self.fonts.contains(&name.to_lowercase())
            {
                Some(name.clone())
            } else {
                None
            }
        });
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(format!(
                "{}    {} × {}    {} DPI",
                profile.encoding,
                self.display.resolution.0,
                self.display.resolution.1,
                self.display.dpi
            ))
            .child(toggles)
            .when_some(missing, |d, font| {
                let mut row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(format!("{} · {font}", label("import.substitute")));
                for (i, key) in [
                    "",
                    "Segoe UI",
                    "Arial",
                    "Consolas",
                    "Helvetica",
                    "DejaVu Sans",
                    "Noto Sans",
                ]
                .into_iter()
                .enumerate()
                {
                    if !key.is_empty() && !self.fonts.contains(&key.to_lowercase()) {
                        continue;
                    }
                    let value = (!key.is_empty()).then_some(key);
                    row = row.child(
                        Button::new(("import-font", i))
                            .small()
                            .label(if key.is_empty() {
                                label("import.keep")
                            } else {
                                key.to_string()
                            })
                            .selected(self.replacement == value)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.replacement = value;
                                s.rebuild(cx);
                            })),
                    );
                }
                d.child(row)
            })
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(sample(&preview.draft, self.groups[0], 0, cx))
                    .child(sample(&preview.draft, self.groups[1], 1, cx)),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label("import.diff")),
            );
        if preview.changes.is_empty() {
            body = body.child(label("import.empty"));
        }
        for line in &preview.changes {
            body = body.child(div().child(line.clone()));
        }
        for (i, tabs) in preview.draft.imported.tabs.iter().enumerate() {
            for tab in tabs {
                body = body.child(format!(
                    "{} {}   {}    {}    {}",
                    if i == 0 { "L" } else { "R" },
                    if tab.active { "●" } else { "○" },
                    tab.title,
                    tab.path,
                    tab.filter
                ));
            }
        }
        if !profile.redirects.is_empty() {
            body = body.child(label("import.external"));
            for (i, (section, path)) in profile.redirects.iter().enumerate() {
                let source = PathBuf::from(self.input.read(cx).value().trim().trim_matches('"'));
                let target = source.with_file_name(path).display().to_string();
                body = body.child(
                    Button::new(("import-redirect", i))
                        .small()
                        .label(format!("[{section}]  {path}"))
                        .on_click(cx.listener(move |s, _, win, cx| {
                            s.input
                                .update(cx, |field, cx| field.set_value(target.clone(), win, cx))
                        })),
                );
            }
        }
        if !preview.skipped.is_empty() || !profile.notes.is_empty() {
            body = body.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label("import.report")),
            );
            for s in &preview.skipped {
                body = body.child(s.clone());
            }
            for note in &profile.notes {
                body = body.child(format!(
                    "[{}] {} · {}",
                    note.section,
                    note.key,
                    reason(note.reason)
                ));
            }
        }
        body
    }
}
impl Render for Wizard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_2().pb_2().pr_2().text_sm();
        if let Some(error) = self.error.clone() {
            body = body.child(div().text_color(cx.theme().danger).child(error));
        }
        if let (Some(profile), Some(preview)) = (&self.profile, &self.preview) {
            body = body.child(self.report(profile, preview, cx));
        } else {
            body = body.child(label("import.help"));
            if self.base.imported.tabs.iter().any(|t| !t.is_empty()) {
                body = body.child(label("import.saved_tabs"));
                for tab in self.base.imported.tabs.iter().flatten() {
                    body = body.child(format!("{}   {}", tab.title, tab.path));
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.input)
                                .id("import-path")
                                .aria_label(label("import.pick")),
                        ),
                    )
                    .child(
                        Button::new("import-pick")
                            .label("…")
                            .tooltip(label("import.pick"))
                            .on_click(cx.listener(|s, _, win, cx| s.choose(win, cx))),
                    )
                    .child(
                        Button::new("import-encoding")
                            .label(ENCODINGS[self.encoding].0)
                            .tooltip(label("import.encoding"))
                            .dropdown_caret(true)
                            .dropdown_menu({
                                let owner = cx.weak_entity();
                                let current = self.encoding;
                                move |mut menu, _, _| {
                                    for (i, (name, _)) in ENCODINGS.iter().enumerate() {
                                        let owner = owner.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(*name)
                                                .checked(i == current)
                                                .on_click(move |_, _, cx| {
                                                    let _ = owner.update(cx, |s, cx| {
                                                        if s.encoding != i {
                                                            s.encoding = i;
                                                            s.invalidate(cx);
                                                        }
                                                    });
                                                }),
                                        );
                                    }
                                    menu
                                }
                            }),
                    )
                    .child(
                        Button::new("import-read")
                            .primary()
                            .label(label(if self.busy {
                                "status.loading"
                            } else {
                                "import.read"
                            }))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.read(cx))),
                    ),
            )
            .child(div().min_h_0().flex_1().overflow_y_scrollbar().child(body))
    }
}
