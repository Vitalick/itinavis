use super::*;
use itinavis_ui_components::ButtonGroup;

fn inherited() -> String {
    label("server.inherit")
}

fn choice<T: Copy + PartialEq + 'static>(
    id: impl Into<ElementId>,
    current: T,
    options: Vec<(T, String)>,
    busy: bool,
    cx: &Context<Manager>,
    set: impl Fn(&mut Form, T) + Copy + 'static,
) -> AnyElement {
    let owner = cx.weak_entity();
    let title = options
        .iter()
        .find(|(v, _)| *v == current)
        .map(|(_, title)| title.clone())
        .unwrap_or_else(inherited);
    Button::new(id)
        .small()
        .disabled(busy)
        .dropdown_caret(true)
        .label(title)
        .dropdown_menu(move |menu, _, _| {
            let mut menu = menu.scrollable(true);
            for (value, name) in &options {
                let owner = owner.clone();
                let value = *value;
                menu = menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(value == current)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |m, cx| {
                                set(&mut m.appearance, value);
                                m.error = None;
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        })
        .into_any_element()
}

fn yes_no(value: Option<bool>) -> String {
    value.map_or_else(inherited, |on| {
        label(if on {
            "server.transport.option_on"
        } else {
            "server.transport.option_off"
        })
    })
}

fn family(value: Option<u8>) -> String {
    match value {
        Some(4) => "IPv4".to_owned(),
        Some(6) => "IPv6".to_owned(),
        Some(0) => label("server.transport.ip_auto"),
        _ => inherited(),
    }
}

fn logging(value: Option<Logging>) -> String {
    value.map_or_else(inherited, |mode| label(mode.label()))
}

fn weight(n: u16) -> String {
    match n {
        400 => label("server.font.normal"),
        700 => label("server.font.bold"),
        _ => n.to_string(),
    }
}

pub(in crate::remote::profiles) fn face_text(value: Option<Face>) -> String {
    let Some(face) = value else {
        return inherited();
    };
    let mut parts = vec![weight(face.weight)];
    for (enabled, key) in [
        (face.italic, "server.font.italic"),
        (face.underline, "server.font.underline"),
        (face.strike, "server.font.strike"),
    ] {
        if enabled {
            parts.push(label(key));
        }
    }
    parts.join(" · ")
}

fn layout(value: Option<Emulation>) -> String {
    value.map_or_else(
        || label("server.layout.layout_auto"),
        |e| e.term().to_owned(),
    )
}

pub(in crate::remote::profiles) fn keymap_text(value: Option<&Keymap>) -> String {
    let Some(map) = value else { return inherited() };
    let mut parts = vec![layout(map.layout)];
    parts.extend(
        map.bindings
            .iter()
            .map(|(from, to)| format!("{from} → {to}")),
    );
    parts.join(", ")
}

impl Manager {
    pub(super) fn face_editor(&self, busy: bool, cx: &Context<Self>) -> AnyElement {
        let face = self.appearance.face;
        let mut weights = vec![100, 200, 300, 400, 500, 600, 700, 800, 900];
        if let Some(face) = face
            && !weights.contains(&face.weight)
        {
            weights.push(face.weight);
            weights.sort_unstable();
        }
        let mut options = vec![(None, inherited())];
        options.extend(weights.into_iter().map(|n| (Some(n), weight(n))));
        let mut group = ButtonGroup::new("server-face-flags")
            .small()
            .outline()
            .disabled(busy);
        let style = face.unwrap_or_default();
        for (index, (key, enabled)) in [
            ("server.font.italic", style.italic),
            ("server.font.underline", style.underline),
            ("server.font.strike", style.strike),
        ]
        .into_iter()
        .enumerate()
        {
            group = group.child(
                Button::new(key)
                    .label(label(key))
                    .selected(enabled)
                    .toggled(enabled)
                    .on_click(cx.listener(move |m, _, _, cx| {
                        let face = m.appearance.face.get_or_insert_default();
                        let flag = match index {
                            0 => &mut face.italic,
                            1 => &mut face.underline,
                            _ => &mut face.strike,
                        };
                        *flag = !*flag;
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(choice(
                "server-face-weight",
                face.map(|f| f.weight),
                options,
                busy,
                cx,
                |f, weight| {
                    f.face = weight.map(|weight| Face {
                        weight,
                        ..f.face.unwrap_or_default()
                    });
                },
            ))
            .child(group)
            .into_any_element()
    }

    pub(in crate::remote::profiles) fn transport_rows(
        &self,
        row: impl Fn(&'static str, AnyElement) -> Div,
        busy: bool,
        cx: &Context<Self>,
    ) -> Div {
        let f = &self.appearance;
        let toggle = || {
            [None, Some(true), Some(false)]
                .map(|v| (v, yes_no(v)))
                .to_vec()
        };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(row(
                "server.transport.keepalive_max",
                Input::new(&f.keepalive_max)
                    .id("server.transport.keepalive_max")
                    .small()
                    .aria_label(label("server.transport.keepalive_max"))
                    .disabled(busy)
                    .into_any_element(),
            ))
            .child(row(
                "server.transport.ip_family",
                choice(
                    "server.transport.ip_family",
                    f.address_family,
                    [None, Some(0), Some(4), Some(6)]
                        .map(|v| (v, family(v)))
                        .to_vec(),
                    busy,
                    cx,
                    |f, v| f.address_family = v,
                ),
            ))
            .child(row(
                "server.transport.nodelay",
                choice(
                    "server.transport.nodelay",
                    f.nodelay,
                    toggle(),
                    busy,
                    cx,
                    |f, v| f.nodelay = v,
                ),
            ))
            .child(row(
                "server.transport.compression",
                choice(
                    "server.transport.compression",
                    f.compression,
                    toggle(),
                    busy,
                    cx,
                    |f, v| f.compression = v,
                ),
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("server.transport.transport_hint")),
            )
    }

    fn keymap_editor(&self, busy: bool, cx: &Context<Self>) -> AnyElement {
        let map = self.appearance.keymap.as_ref();
        let mut layouts = vec![(None, inherited()), (Some(None), layout(None))];
        layouts.extend(
            Emulation::ALL
                .into_iter()
                .map(|e| (Some(Some(e)), layout(Some(e)))),
        );
        let mut rows = div().flex().flex_col().gap_1().child(
            div()
                .flex()
                .gap_1()
                .flex_wrap()
                .child(choice(
                    "server-layout",
                    map.map(|m| m.layout),
                    layouts,
                    busy,
                    cx,
                    |f, v| {
                        f.keymap = v.map(|layout| Keymap {
                            layout,
                            ..f.keymap.take().unwrap_or_default()
                        })
                    },
                ))
                .child(
                    Button::new("server-add-key")
                        .small()
                        .label(label("server.terminal.add_binding"))
                        .disabled(
                            busy || map.is_some_and(|m| m.bindings.len() >= Keymap::KEYS.len()),
                        )
                        .on_click(cx.listener(|m, _, _, cx| {
                            let map = m.appearance.keymap.get_or_insert_default();
                            if let Some(&key) = Keymap::KEYS
                                .iter()
                                .find(|&&k| !map.bindings.contains_key(k))
                            {
                                map.bindings.insert(key.into(), key.into());
                            }
                            cx.notify();
                        })),
                ),
        );
        if let Some(map) = map {
            for (from, to) in &map.bindings {
                let Some(&source) = Keymap::KEYS.iter().find(|&&key| key == from) else {
                    continue;
                };
                let targets = Keymap::KEYS.iter().chain(Keymap::CODES);
                let Some(&target) = targets.clone().find(|&&key| key == to) else {
                    continue;
                };
                let keys = Keymap::KEYS
                    .iter()
                    .copied()
                    .filter(|&key| key == source || !map.bindings.contains_key(key))
                    .map(|k| (k, k.to_uppercase()))
                    .collect();
                let codes = targets.map(|&k| (k, k.to_uppercase())).collect();
                rows = rows.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_1()
                        .child(choice(
                            format!("server-key-source-{source}"),
                            source,
                            keys,
                            busy,
                            cx,
                            move |f, key| {
                                if let Some(map) = f.keymap.as_mut()
                                    && let Some(action) = map.bindings.remove(source)
                                {
                                    map.bindings.insert(key.into(), action);
                                }
                            },
                        ))
                        .child("→")
                        .child(choice(
                            format!("server-key-target-{source}"),
                            target,
                            codes,
                            busy,
                            cx,
                            move |f, key| {
                                if let Some(map) = f.keymap.as_mut() {
                                    map.bindings.insert(source.into(), key.into());
                                }
                            },
                        ))
                        .child(
                            Button::new(format!("server-key-remove-{source}"))
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .accessibility_label(format!("{} {source}", label("common.delete")))
                                .disabled(busy)
                                .on_click(cx.listener(move |m, _, _, cx| {
                                    if let Some(map) = m.appearance.keymap.as_mut() {
                                        map.bindings.remove(source);
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }
        }
        rows.into_any_element()
    }

    pub(in crate::remote::profiles) fn terminal_rows(
        &self,
        row: impl Fn(&'static str, AnyElement) -> Div,
        busy: bool,
        cx: &Context<Self>,
    ) -> Div {
        let modes = [
            None,
            Some(Logging::Off),
            Some(Logging::Text),
            Some(Logging::Raw),
        ]
        .map(|v| (v, logging(v)))
        .to_vec();
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(row("server.terminal.keymap", self.keymap_editor(busy, cx)))
            .child(row(
                "server.terminal.logging",
                choice(
                    "server.terminal.logging",
                    self.appearance.logging,
                    modes,
                    busy,
                    cx,
                    |f, v| f.logging = v,
                ),
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("server.terminal.logging_hint")),
            )
    }
}

pub(super) fn apply_changes(
    p: &mut Preferences,
    patch: &Preferences,
    update: &mut impl FnMut(&'static str, String, String) -> bool,
) {
    if update(
        "server.font.style",
        face_text(p.face),
        face_text(patch.face),
    ) {
        p.face = patch.face;
    }
    if update(
        "server.terminal.logging",
        logging(p.logging),
        logging(patch.logging),
    ) {
        p.logging = patch.logging;
    }
    if update(
        "server.terminal.keymap",
        keymap_text(p.keymap.as_ref()),
        keymap_text(patch.keymap.as_ref()),
    ) {
        p.keymap.clone_from(&patch.keymap);
    }
    if update(
        "server.transport.ip_family",
        family(p.address_family),
        family(patch.address_family),
    ) {
        p.address_family = patch.address_family;
    }
    let number = |n: Option<u32>| n.map_or_else(inherited, |n| n.to_string());
    if update(
        "server.transport.keepalive_max",
        number(p.keepalive_max),
        number(patch.keepalive_max),
    ) {
        p.keepalive_max = patch.keepalive_max;
    }
    if update(
        "server.transport.nodelay",
        yes_no(p.nodelay),
        yes_no(patch.nodelay),
    ) {
        p.nodelay = patch.nodelay;
    }
    if update(
        "server.transport.compression",
        yes_no(p.compression),
        yes_no(patch.compression),
    ) {
        p.compression = patch.compression;
    }
}
