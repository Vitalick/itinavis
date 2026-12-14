//! The profile, defaults and bulk editors share the same color and font controls.
use super::*;
use gpui_kit::component::color_picker::{
    ColorPicker, ColorPickerEvent, ColorPickerState, ColorSelect,
};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use itinavis_terminal::PaletteOverrides;

type Color = Entity<ColorPickerState>;

impl Preferences {
    pub(in crate::remote) fn appearance(&self, cx: &App) -> terminal::Appearance {
        terminal::Appearance::new(
            self.font_family.as_deref(),
            self.font_size,
            PaletteOverrides {
                foreground: self.foreground,
                background: self.background,
                ansi: self.ansi_colors,
            },
            cx,
        )
    }
}

pub(super) struct Form {
    font: Field,
    size: Field,
    foreground: Color,
    background: Color,
    // Allocate the sixteen pickers only for profiles with a custom palette.
    ansi: Option<[Color; 16]>,
}

fn color(value: Option<u32>, win: &mut Window, cx: &mut Context<Manager>) -> Color {
    let field = cx.new(|cx| {
        let picker = ColorPickerState::new(win, cx);
        match value {
            Some(rgb_value) => picker.default_value(rgb(rgb_value)),
            None => picker,
        }
    });
    cx.subscribe_in(
        &field,
        win,
        |m, field, ColorPickerEvent::Change(value), win, cx| {
            // Terminal cells are opaque. Keep the picker in sync with what is saved.
            if let Some(value) = value
                && value.a != 1.
            {
                field.update(cx, |f, cx| {
                    f.set_value(rgb(terminal::packed(*value)), win, cx)
                });
            }
            m.error = None;
            cx.notify();
        },
    )
    .detach();
    field
}

impl Form {
    pub(super) fn new(win: &mut Window, cx: &mut Context<Manager>) -> Self {
        let mut field = || {
            let f = cx.new(|cx| InputState::new(win, cx).placeholder(label("server_inherit")));
            cx.subscribe(&f, |m, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    m.error = None;
                    cx.notify();
                }
            })
            .detach();
            f
        };
        Self {
            font: field(),
            size: field(),
            foreground: color(None, win, cx),
            background: color(None, win, cx),
            ansi: None,
        }
    }

    pub(super) fn load(&mut self, p: &Preferences, win: &mut Window, cx: &mut Context<Manager>) {
        self.font.update(cx, |f, cx| {
            f.set_value(p.font_family.clone().unwrap_or_default(), win, cx)
        });
        self.size.update(cx, |f, cx| {
            f.set_value(
                p.font_size.map(|n| n.to_string()).unwrap_or_default(),
                win,
                cx,
            )
        });
        self.load_colors(p, win, cx);
    }

    pub(super) fn load_colors(
        &mut self,
        p: &Preferences,
        win: &mut Window,
        cx: &mut Context<Manager>,
    ) {
        for (field, value) in [
            (&self.foreground, p.foreground),
            (&self.background, p.background),
        ] {
            field.update(cx, |f, cx| match value {
                Some(v) => f.set_value(rgb(v), win, cx),
                None => f.clear_value(win, cx),
            });
        }
        self.ansi = p
            .ansi_colors
            .map(|palette| palette.map(|v| color(Some(v), win, cx)));
    }

    pub(super) fn draft(&self, scheme: &str, cx: &App) -> Preferences {
        let family = text(&self.font, cx);
        let size = text(&self.size, cx);
        let read = |f: &Color| f.read(cx).value().map(terminal::packed);
        Preferences {
            terminal_scheme: (scheme != "server_inherit").then(|| scheme.to_owned()),
            font_family: (!family.is_empty()).then_some(family),
            font_size: (!size.is_empty()).then(|| size.parse().unwrap_or(0)),
            foreground: read(&self.foreground),
            background: read(&self.background),
            ansi_colors: self
                .ansi
                .as_ref()
                .map(|colors| std::array::from_fn(|i| read(&colors[i]).unwrap_or_default())),
            ..Default::default()
        }
    }
}

impl Manager {
    fn copy_colors(&mut self, id: u64, win: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.store.read(cx).data.profile(id) else {
            return;
        };
        let colors = Preferences {
            terminal_scheme: p.prefs.terminal_scheme.clone(),
            foreground: p.prefs.foreground,
            background: p.prefs.background,
            ansi_colors: p.prefs.ansi_colors,
            ..Default::default()
        };
        let scheme = colors.scheme().map_or("server_inherit", Scheme::key);
        self.scheme
            .update(cx, |f, cx| f.set_selected_value(&scheme, win, cx));
        self.appearance.load_colors(&colors, win, cx);
        if self.page == Page::Batch {
            self.changes
                .extend(["ssh_scheme", "base_text", "base_bg", "server_ansi"]);
        }
        cx.notify();
    }

    fn copy_colors_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let store = self.store.clone();
        let custom = |p: &Profile| {
            p.storage.is_none()
                && (p.prefs.foreground.is_some()
                    || p.prefs.background.is_some()
                    || p.prefs.ansi_colors.is_some())
        };
        let data = store.read(cx);
        Button::new("server-copy-colors")
            .small()
            .ghost()
            .label(label("server_copy_colors"))
            .disabled(data.busy || !data.data.profiles.iter().any(custom))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, cx| {
                let mut menu = menu.scrollable(true);
                for p in store.read(cx).data.profiles.iter().filter(|p| custom(p)) {
                    let name = if p.group.is_empty() {
                        p.name.clone()
                    } else {
                        format!("{} / {}", p.group, p.name)
                    };
                    let id = p.id;
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(name).on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |m, cx| m.copy_colors(id, win, cx));
                    }));
                }
                menu
            })
    }

    pub(super) fn appearance_rows(
        &self,
        row: impl Fn(&'static str, AnyElement) -> Div,
        busy: bool,
        cx: &Context<Self>,
    ) -> Div {
        let form = &self.appearance;
        let draft = form.draft(value(&self.scheme, cx), cx);
        let prefs = if self.page == Page::Defaults {
            draft
        } else {
            draft.resolved(&self.store.read(cx).data.defaults)
        };
        let scheme = prefs.scheme().unwrap_or_else(|| {
            self.owner
                .upgrade()
                .map(|w| w.read(cx).settings.scheme)
                .unwrap_or_default()
        });
        let appearance = prefs.appearance(cx);
        let palette = appearance.palette(scheme, cx);
        let colors = palette.ansi_colors();
        let mut rows = div().flex().flex_col().flex_shrink_0().gap_1();
        for (name, field) in [
            ("server_font", &form.font),
            ("server_font_size", &form.size),
        ] {
            rows = rows.child(row(
                name,
                Input::new(field)
                    .id(name)
                    .small()
                    .aria_label(label(name))
                    .disabled(busy)
                    .into_any_element(),
            ));
        }
        if let Err(key) = prefs.validate() {
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(label(key)),
            );
        } else if prefs.font_family.is_some() && !appearance.uses_custom_font() {
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("server_font_fallback")),
            );
        }
        for (key, field) in [
            ("base_text", &form.foreground),
            ("base_bg", &form.background),
        ] {
            let reset = field.clone();
            rows = rows.child(row(
                key,
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div().min_w_0().flex_1().child(
                            ColorSelect::new(field)
                                .small()
                                .featured_colors(colors.map(|c| rgb(c).into()).to_vec())
                                .placeholder(label("server_inherit"))
                                .accessibility_label(label(key)),
                        ),
                    )
                    .child(
                        Button::new(("reset-color", field.entity_id()))
                            .small()
                            .ghost()
                            .label(label("server_reset_color"))
                            .disabled(busy || field.read(cx).value().is_none())
                            .on_click(cx.listener(move |_, _, win, cx| {
                                reset.update(cx, |f, cx| f.clear_value(win, cx));
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            ));
        }
        let custom = form.ansi.is_some();
        let mut ansi = div().flex().flex_col().gap_1();
        if let Some(slots) = &form.ansi {
            for (bank, group) in slots.chunks(8).enumerate() {
                ansi = ansi.child(div().flex().flex_wrap().gap_1().items_center().children(
                    group.iter().enumerate().map(|(slot, f)| {
                        let index = bank * 8 + slot;
                        ColorPicker::new(f)
                            .small()
                            .accessibility_label(format!("ANSI {index}"))
                            .label(index.to_string())
                    }),
                ));
            }
        }
        ansi = ansi.child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(
                    Button::new("server-ansi-toggle")
                        .small()
                        .label(label(if custom {
                            "server_reset_ansi"
                        } else {
                            "server_edit_ansi"
                        }))
                        .disabled(busy)
                        .on_click(cx.listener(move |m, _, win, cx| {
                            m.appearance.ansi =
                                (!custom).then(|| colors.map(|v| color(Some(v), win, cx)));
                            cx.notify();
                        })),
                )
                .child(self.copy_colors_menu(cx)),
        );
        rows.child(row("server_ansi", ansi.into_any_element()))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("server_palette_hint")),
            )
            .child(terminal::preview_with(&appearance, &palette, cx).max_h(rems(10.)))
    }
}

pub(super) fn apply_changes(
    p: &mut Preferences,
    patch: &Preferences,
    fields: &BTreeSet<&str>,
    update: &mut impl FnMut(&'static str, String, String) -> bool,
) {
    let inherited = || label("server_inherit");
    let family = |name: &Option<String>| name.clone().unwrap_or_else(inherited);
    if update(
        "server_font",
        family(&p.font_family),
        family(&patch.font_family),
    ) {
        p.font_family.clone_from(&patch.font_family);
    }
    let size = |v: Option<u16>| v.map_or_else(inherited, |n| n.to_string());
    if update("server_font_size", size(p.font_size), size(patch.font_size)) {
        p.font_size = patch.font_size;
    }
    let hex = |v: Option<u32>| v.map_or_else(inherited, |v| format!("#{v:06X}"));
    for (key, current, next) in [
        ("base_text", &mut p.foreground, patch.foreground),
        ("base_bg", &mut p.background, patch.background),
    ] {
        let next = next.filter(|_| fields.contains(key));
        if update(key, hex(*current), hex(next)) {
            *current = next;
        }
    }
    let palette = |colors: Option<[u32; 16]>| {
        colors.map_or_else(inherited, |a| a.map(|c| hex(Some(c))).join(" "))
    };
    let ansi = patch.ansi_colors.filter(|_| fields.contains("server_ansi"));
    if update("server_ansi", palette(p.ansi_colors), palette(ansi)) {
        p.ansi_colors = ansi;
    }
}

#[cfg(test)]
mod tests {
    use super::{Manager, Page, Preferences, Scheme, Store, apply_changes, editor};
    use crate::{Workspace, bind_keys};
    use gpui_kit::{AppContext, TestAppContext, WindowOptions, test::TestWindowExt};
    use itinavis_files::{LocalFiles, Location};
    use std::sync::Arc;

    fn custom() -> Preferences {
        Preferences {
            font_family: Some("Consolas".into()),
            font_size: Some(19),
            foreground: Some(0xdfedfa),
            background: Some(0x030916),
            ansi_colors: Some(std::array::from_fn(|i| (i as u32) * 0x110102)),
            ..Default::default()
        }
    }

    #[test]
    fn custom_defaults_are_inherited_but_builtins_start_with_their_own_colors() {
        let defaults = custom();
        let json = serde_json::to_string(&defaults).unwrap();
        assert_eq!(
            serde_json::from_str::<Preferences>(&json).unwrap(),
            defaults
        );
        assert_eq!(Preferences::default().resolved(&defaults), defaults);
        let mut current = Preferences {
            terminal_scheme: Some(Scheme::Light.key().into()),
            ..Default::default()
        };
        let resolved = current.resolved(&defaults);
        assert_eq!(resolved.font_family, defaults.font_family);
        assert_eq!(resolved.font_size, defaults.font_size);
        assert!(
            resolved.foreground.is_none()
                && resolved.background.is_none()
                && resolved.ansi_colors.is_none()
        );
        apply_changes(
            &mut current,
            &defaults,
            &["server_font_size", "base_text"].into(),
            &mut |key, _, _| matches!(key, "server_font_size" | "base_text"),
        );
        assert_eq!(current.font_size, defaults.font_size);
        assert_eq!(current.foreground, defaults.foreground);
        assert!(
            current.font_family.is_none()
                && current.background.is_none()
                && current.ansi_colors.is_none()
        );
        current.font_size = Some(97);
        assert_eq!(current.validate(), Err("server_size_error"));
        current.font_size = None;
        current.foreground = Some(0x1000000);
        assert_eq!(current.validate(), Err("server_rgb_error"));
        current.font_family = Some("name\nline".into());
        assert_eq!(current.validate(), Err("server_font_error"));
    }

    #[gpui_kit::test]
    async fn profile_editor_previews_resets_and_round_trips_custom_colors(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profiles.json");
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                bind_keys(cx);
                gpui_kit::open_window(WindowOptions::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(folder, win, cx))
                })
            })
            .await
            .unwrap();
        let form = cx
            .update_window(window, |_, win, cx| {
                let store = Store::open(Ok(path), cx);
                workspace.update(cx, |w, cx| {
                    Manager::dialog(store, w.active, Page::Options, None, win, cx)
                })
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            form.update(cx, |m, cx| {
                m.set_prefs(&custom(), win, cx);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            form.update(cx, |m, cx| {
                let prefs = m.profile(cx).prefs;
                assert_eq!(prefs, custom());
                let palette = prefs.appearance(cx).palette(Scheme::Dark, cx);
                assert_eq!(palette.plain().background(), prefs.background.unwrap());
                assert_eq!(palette.ansi_colors(), prefs.ansi_colors.unwrap());
                let mut source = m.profile(cx);
                source.name = "Preset".into();
                source.host = "preset.test".into();
                let source_id = source.id;
                m.store
                    .update(cx, |store, _| store.data.profiles.push(source.clone()));
                m.appearance
                    .size
                    .update(cx, |f, cx| f.set_value("invalid", win, cx));
                assert_eq!(m.profile(cx).prefs.validate(), Err("server_size_error"));
                m.set_prefs(&Preferences::default(), win, cx);
                assert_eq!(m.profile(cx).prefs, Preferences::default());
                m.copy_colors(source_id, win, cx);
                let copied = m.profile(cx).prefs;
                assert_eq!(copied.foreground, prefs.foreground);
                assert_eq!(copied.background, prefs.background);
                assert_eq!(copied.ansi_colors, prefs.ansi_colors);
                assert_eq!(copied.font_family, None);
                assert_eq!(copied.font_size, None);
                let mut preset = source.clone();
                preset.prefs = Preferences {
                    terminal_scheme: Some(Scheme::Light.key().into()),
                    ..Default::default()
                };
                let report = editor::apply_changes(&mut source, &preset, &["server_font"].into());
                assert_eq!(report.len(), 1);
                assert_eq!(source.prefs.ansi_colors, prefs.ansi_colors);
                let report = editor::apply_changes(&mut source, &preset, &["ssh_scheme"].into());
                assert_eq!(report.len(), 4);
                assert_eq!(source.prefs.ansi_colors, None);
                assert_eq!(source.prefs.foreground, None);
                assert_eq!(source.prefs.background, None);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("ssh-scheme", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.press("down", cx);
            win.press("down", cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, _, cx| {
            let prefs = form.read(cx).profile(cx).prefs;
            assert_eq!(prefs.scheme(), Some(Scheme::Light));
            assert_eq!(prefs.ansi_colors, None);
            assert_eq!(prefs.foreground, None);
            assert_eq!(prefs.background, None);
        })
        .unwrap();
    }
}
