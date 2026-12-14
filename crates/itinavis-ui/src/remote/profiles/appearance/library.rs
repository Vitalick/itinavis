//! Library entries are snapshots. Deleting or replacing a scheme never changes
//! profiles which previously copied its colors.
use super::*;
use catalog::ColorPreset;
use itinavis_terminal::Palette;

impl Manager {
    fn choose_palette(&mut self, name: &str, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(preset) = self.store.read(cx).data.palettes.get(name) {
            self.apply_colors(&preset.preferences(), win, cx);
        }
    }

    pub(super) fn edit_palette(
        &self,
        name: Option<String>,
        preset: Option<ColorPreset>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field =
            cx.new(|cx| InputState::new(win, cx).default_value(name.clone().unwrap_or_default()));
        let owner = cx.weak_entity();
        let create = name.is_none();
        let remove = preset.is_none();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let input = field.clone();
            let owner = owner.clone();
            let preset = preset.clone();
            let key = if remove {
                "server_palette_delete"
            } else if create {
                "server_palette_save"
            } else {
                "server_palette_replace"
            };
            dialog
                .confirm()
                .title(label(key))
                .button_props(crate::commands::buttons(if remove {
                    "delete"
                } else {
                    "ssh_save"
                }))
                .child(if create {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            Input::new(&field)
                                .id("server-palette-name")
                                .aria_label(label("server_palette_name")),
                        )
                        .child(div().text_xs().child(label("server_palette_hint_name")))
                } else {
                    div().child(name.clone().unwrap_or_default())
                })
                .on_ok(move |_, win, cx| {
                    let name = text(&input, cx);
                    owner
                        .update(cx, |m, cx| {
                            let mut next = m.store.read(cx).data.clone();
                            if m.store.read(cx).busy {
                                return false;
                            }
                            if create
                                && next
                                    .palettes
                                    .keys()
                                    .any(|k| k.to_lowercase() == name.to_lowercase())
                            {
                                m.error = Some("server_palette_duplicate");
                                cx.notify();
                                return true;
                            }
                            if let Some(p) = preset.clone() {
                                next.palettes.insert(name, p);
                            } else {
                                next.palettes.remove(&name);
                            }
                            m.commit_catalog(next, None, CatalogChange::Palette, win, cx);
                            true
                        })
                        .unwrap_or(true)
                })
        });
    }

    pub(super) fn palette_library(
        &self,
        scheme: Scheme,
        colors: &Palette,
        busy: bool,
        cx: &Context<Self>,
    ) -> Div {
        let owner = cx.weak_entity();
        let store = self.store.clone();
        let empty = store.read(cx).data.palettes.is_empty();
        let snapshot = ColorPreset {
            scheme: scheme.key().to_owned(),
            foreground: colors.plain().foreground(),
            background: colors.plain().background(),
            ansi: colors.ansi_colors(),
        };
        let save = snapshot.clone();
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(
                Button::new("server-palettes")
                    .small()
                    .dropdown_caret(true)
                    .label(label("server_palette_library"))
                    .disabled(busy || empty)
                    .dropdown_menu(move |mut menu, win, cx| {
                        menu = menu.scrollable(true);
                        let names = store
                            .read(cx)
                            .data
                            .palettes
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>();
                        for name in &names {
                            let owner = owner.clone();
                            let selected = name.clone();
                            menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                                move |_, win, cx| {
                                    let _ = owner
                                        .update(cx, |m, cx| m.choose_palette(&selected, win, cx));
                                },
                            ));
                        }
                        menu = menu.separator();
                        for (key, preset) in [
                            ("server_palette_replace", Some(snapshot.clone())),
                            ("server_palette_delete", None),
                        ] {
                            let editing = owner.clone();
                            let names = names.clone();
                            menu = menu.submenu(label(key), win, cx, move |mut menu, _, _| {
                                menu = menu.scrollable(true);
                                for name in &names {
                                    let owner = editing.clone();
                                    let selected = name.clone();
                                    let value = preset.clone();
                                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                                        move |_, win, cx| {
                                            let _ = owner.update(cx, |m, cx| {
                                                m.edit_palette(
                                                    Some(selected.clone()),
                                                    value.clone(),
                                                    win,
                                                    cx,
                                                )
                                            });
                                        },
                                    ));
                                }
                                menu
                            });
                        }
                        menu
                    }),
            )
            .child(
                Button::new("server-palette-save")
                    .small()
                    .disabled(busy)
                    .label(label("server_palette_save"))
                    .on_click(cx.listener(move |m, _, win, cx| {
                        m.edit_palette(None, Some(save.clone()), win, cx)
                    })),
            )
    }
}
