use super::*;
use itinavis_files_ui::{FileLayout, IconDetails, IconMode, IconRule, IconScale};

impl Preferences {
    pub(super) fn icon_fields(&self, cx: &Context<Self>) -> Vec<Field> {
        let options = self.options().icons;
        let details = [
            ("icons_both", IconDetails::Both),
            ("icons_programs", IconDetails::Programs),
            ("icons_links", IconDetails::Shortcuts),
            ("icons_neither", IconDetails::Neither),
        ];
        let sizes = [
            ("icons_small", IconScale::Small),
            ("icons_normal", IconScale::Normal),
            ("icons_large", IconScale::Large),
        ];
        let mut fields = vec![
            self.choice(
                "icons_mode",
                [
                    ("icons_desktop", IconMode::System),
                    ("icons_type", IconMode::ByType),
                    ("icons_standard", IconMode::Standard),
                    ("icons_hidden", IconMode::Hidden),
                ],
                options.mode,
                |s, v| s.edit(|o| o.icons.mode = v),
                cx,
            ),
            Field::new(
                "icons_hint",
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("icons_hint")),
            ),
        ];
        if options.mode == IconMode::System {
            fields.extend([
                self.choice(
                    "icons_local",
                    details,
                    options.local,
                    |s, v| s.edit(|o| o.icons.local = v),
                    cx,
                ),
                self.choice(
                    "icons_network",
                    details,
                    options.network,
                    |s, v| s.edit(|o| o.icons.network = v),
                    cx,
                ),
                self.choice(
                    "icons_removable",
                    details,
                    options.removable,
                    |s, v| s.edit(|o| o.icons.removable = v),
                    cx,
                ),
            ]);
        }
        if options.mode != IconMode::Hidden {
            fields.extend([
                self.choice(
                    "icons_list",
                    sizes,
                    options.list,
                    |s, v| s.edit(|o| o.icons.list = v),
                    cx,
                ),
                self.choice(
                    "icons_tiles",
                    sizes,
                    options.tiles,
                    |s, v| s.edit(|o| o.icons.tiles = v),
                    cx,
                ),
                self.pane_check("icons_shortcuts", |o| &mut o.icons.shortcuts, cx),
                self.check(
                    "hidden_badge",
                    self.options().hidden_overlay,
                    |s, v| s.edit(|o| o.set_hidden_overlay(v)),
                    cx,
                ),
                self.check(
                    "icons_system_badge",
                    self.options().system_overlay(),
                    |s, v| s.edit(|o| o.icons.system = Some(v)),
                    cx,
                ),
            ]);
        }
        if !self.current && matches!(options.mode, IconMode::System | IconMode::ByType) {
            fields.push(self.icon_rules_field(cx));
        }
        fields
    }

    pub(super) fn icon_sample(&self, win: &Window, cx: &App) -> Div {
        let options = self.options().icons;
        if options.mode == IconMode::Hidden {
            return div().child("Itinavis.txt");
        }
        let scale = f32::from(win.rem_size()) * win.scale_factor();
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .items_center()
            .p_3()
            .bg(cx.theme().colors.list)
            .rounded(cx.theme().radius)
            .children(
                [
                    ("icons_list", FileLayout::List),
                    ("view_small_icons", FileLayout::SmallIcons),
                    ("view_large_icons", FileLayout::LargeIcons),
                ]
                .map(|(key, layout)| {
                    let edge = layout.icon_size();
                    let pixels = (scale * options.size(edge)).round() as u32;
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(options.sample(layout != FileLayout::List, edge, cx))
                        .child(
                            div()
                                .text_sm()
                                .child(format!("{} · {pixels} px", label(key))),
                        )
                }),
            )
    }

    fn icon_rules_field(&self, cx: &Context<Self>) -> Field {
        let mut body = div().flex().flex_col().gap_2().min_w_0().child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label("icons_priority")),
        );
        for (i, rule) in self.draft.icon_rules.iter().enumerate() {
            let mut row = div()
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .child(div().size_6().flex_none().child(rule.preview()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(rule.pattern.clone()),
                );
            for (id, icon, by) in [
                ("bar_earlier", IconName::ArrowUp, -1),
                ("bar_later", IconName::ArrowDown, 1),
            ] {
                let other = i
                    .checked_add_signed(by)
                    .filter(|k| *k < self.draft.icon_rules.len());
                row = row.child(
                    Button::new((id, i))
                        .small()
                        .ghost()
                        .icon(icon)
                        .tooltip(label(id))
                        .accessibility_label(label(id))
                        .disabled(other.is_none())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(other) = other {
                                s.draft.icon_rules.swap(i, other);
                                cx.notify();
                            }
                        })),
                );
            }
            body = body.child(
                row.child(
                    Button::new(("remove-icon", i))
                        .small()
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip(label("menu_delete"))
                        .accessibility_label(label("menu_delete"))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.draft.icon_rules.remove(i);
                            cx.notify();
                        })),
                ),
            );
        }
        Field::new(
            "icons_rules",
            body.child(div().text_sm().child(label("icons_extensions")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            div()
                                .flex_1()
                                .min_w(rems(8.))
                                .child(Input::new(&self.icon_pattern).small()),
                        )
                        .child(
                            Button::new("icons_bind")
                                .small()
                                .label(label("icons_bind"))
                                .on_click(cx.listener(|s, _, win, cx| {
                                    let pattern = s.icon_pattern.read(cx).value().trim().to_owned();
                                    if pattern.trim_matches([',', ';', ' ', '*', '.']).is_empty()
                                        || pattern.contains(['/', '\\'])
                                    {
                                        s.error = Some(label("icons_extensions"));
                                        cx.notify();
                                        return;
                                    }
                                    s.pick_icon(pattern, false, win, cx);
                                })),
                        )
                        .child(
                            Button::new("icons_folder")
                                .small()
                                .label(label("icons_folder"))
                                .on_click(cx.listener(|s, _, win, cx| s.pick_folder(win, cx))),
                        ),
                ),
        )
    }

    fn pick_folder(&self, win: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(label("icons_folder").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(folder) = paths.first() else { return };
            let _ = owner.update_in(cx, |s, win, cx| {
                if let Some(path) = folder.to_str() {
                    s.pick_icon(path.to_owned(), true, win, cx);
                } else {
                    s.error = Some(label("association_bad_path"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn pick_icon(&self, pattern: String, folder: bool, win: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("icons_pick").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let rule = cx
                .background_spawn(async move { IconRule::from_file(folder, pattern, &path) })
                .await;
            let _ = owner.update_in(cx, |s, win, cx| {
                if let Some(rule) = rule {
                    s.draft.icon_rules.insert(0, rule);
                    if !folder {
                        s.icon_pattern
                            .update(cx, |input, cx| input.set_value("", win, cx));
                    }
                    s.error = None;
                } else {
                    s.error = Some(label("icons_bad_image"));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
