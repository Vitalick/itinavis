use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tooltip::Tooltip;
use itinavis_ui_components::DropdownMenu;
use itinavis_viewer::document::{Mode, Scope};

impl Preferences {
    pub(super) fn units_field(&self, cx: &Context<Self>) -> Field {
        let current = self.draft.viewers.size_units;
        let owner = cx.weak_entity();
        Field::new(
            "units.system",
            Button::new("viewer-size-units")
                .small()
                .dropdown_caret(true)
                .label(current.title())
                .dropdown_menu(move |mut menu, _, _| {
                    for unit in itinavis::sizes::Units::ALL {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(unit.title())
                                .checked(unit == current)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |p, cx| {
                                        p.draft.viewers.size_units = unit;
                                        p.edit(|o| o.exact_bytes = false);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                }),
        )
        .labelled()
    }

    pub(super) fn viewer_fields(&self, cx: &Context<Self>) -> Vec<Field> {
        let rules = &self.draft.viewers;
        let current = rules.download_mib.clamp(1, 256);
        let units = rules.size_units;
        let owner = cx.weak_entity();
        let mut rows = vec![
            Field::new(
                "viewer.auto_limit",
                Button::new("viewer-limit")
                    .small()
                    .dropdown_caret(true)
                    .label(units.format(u64::from(current) << 20))
                    .dropdown_menu(move |mut menu, _, _| {
                        for mib in [1u16, 2, 4, 8, 16, 32, 64, 96, 128, 192, 256] {
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(units.format(u64::from(mib) << 20))
                                    .checked(mib == current)
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |p, cx| {
                                            p.draft.viewers.download_mib = mib;
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .labelled()
            .hint("viewer.limit_hint", cx),
            self.units_field(cx),
            self.check(
                "viewer.document.keep_mode",
                rules.remember,
                |p, value| p.draft.viewers.remember = value,
                cx,
            )
            .hint("viewer.document.patterns", cx),
        ];
        for (i, rule) in rules.formats.iter().enumerate() {
            let name = rule.kind.name();
            let available = rule.kind.available();
            let top = div()
                .flex()
                .flex_wrap()
                .gap_1()
                .items_center()
                .child(
                    div().min_w_0().flex_1().child(
                        Checkbox::new(("viewer-active", i))
                            .label(name)
                            .checked(rule.enabled)
                            .on_change(cx.listener(move |p, v, _, cx| {
                                p.draft.viewers.formats[i].enabled = *v;
                                cx.notify();
                            })),
                    ),
                )
                .when(!available, |bar| {
                    let plugin = rule.kind.plugin();
                    let status = itinavis_plugins::registry()
                        .entries()
                        .iter()
                        .find(|entry| entry.id == plugin.id())
                        .map(crate::plugin_settings::status)
                        .unwrap_or_else(|| label("plugins.state.missing"));
                    let hint = format!("{} · {status}", plugin.library_name());
                    bar.child(
                        div()
                            .id(("viewer-status", i))
                            .max_w(px(144.))
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(status)
                            .tooltip(move |win, cx| Tooltip::new(hint.clone()).build(win, cx)),
                    )
                })
                .children(
                    [("↑", -1isize, "toolbar.earlier"), ("↓", 1, "toolbar.later")]
                        .into_iter()
                        .map(|(arrow, by, key)| {
                            let other = i
                                .checked_add_signed(by)
                                .filter(|v| *v < rules.formats.len());
                            Button::new((key, i))
                                .small()
                                .label(arrow)
                                .tooltip(label(key))
                                .disabled(other.is_none())
                                .on_click(cx.listener(move |p, _, _, cx| {
                                    if let Some(other) = other {
                                        p.draft.viewers.formats.swap(i, other);
                                        cx.notify();
                                    }
                                }))
                        }),
                )
                .child(
                    Button::new(("test-viewer", i))
                        .small()
                        .label(label("viewer.document.sample"))
                        .disabled(!available)
                        .on_click(cx.listener(move |p, _, win, cx| {
                            let sample =
                                cx.new(|_| PreviewPane::sample(&p.draft.viewers.formats[i]));
                            win.open_dialog(cx, move |d, win, _| {
                                let viewport = win.viewport_size();
                                d.title(name)
                                    .width((viewport.width - px(96.)).min(px(880.)))
                                    .child(
                                        div()
                                            .h((viewport.height - px(180.)).min(px(490.)))
                                            .child(sample.clone()),
                                    )
                            });
                        })),
                );
            let owner = cx.weak_entity();
            let current = rule.scope;
            let scopes = [
                ("viewer.document.everywhere", Scope::All),
                ("viewer.document.local_only", Scope::Local),
                ("viewer.document.remote_only", Scope::Remote),
            ];
            let scope = Button::new(("scope", i))
                .small()
                .dropdown_caret(true)
                .label(label(scopes.iter().find(|s| s.1 == current).unwrap().0))
                .dropdown_menu(move |mut menu, _, _| {
                    for (key, s) in scopes {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label(key))
                                .checked(s == current)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |p, cx| {
                                        p.draft.viewers.formats[i].scope = s;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                });
            let fields = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div().min_w_0().flex_1().child(
                        Input::new(&self.patterns[name])
                            .id(("patterns", i))
                            .small()
                            .aria_label(name),
                    ),
                )
                .child(scope);
            let mode = div().flex().flex_wrap().gap_1().children(
                [
                    ("viewer.document.raw", Mode::Source),
                    ("viewer.document.rich", Mode::Formatted),
                    ("viewer.document.both", Mode::Both),
                ]
                .into_iter()
                .map(|(key, m)| {
                    Button::new((key, i))
                        .small()
                        .label(label(key))
                        .selected(rule.mode == m)
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.draft.viewers.set_default_mode(i, m);
                            cx.notify();
                        }))
                }),
            );
            rows.push(Field::new(
                "viewer.document.formats",
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .border_1()
                    .rounded_md()
                    .border_color(cx.theme().border)
                    .child(top)
                    .child(fields)
                    .child(mode),
            ));
        }
        rows
    }
}
