use super::*;
use itinavis_files_ui::FileColors;

const COLORS: [&str; 5] = [
    "settings.style.text",
    "settings.style.background",
    "settings.style.marked_row",
    "settings.style.cursor_row",
    "settings.style.cursor_text",
];

struct Palette {
    colors: [Entity<InputState>; 5],
    inverse_cursor: bool,
    inverse_selection: bool,
}
fn field(value: String, win: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(win, cx).default_value(value))
}
impl Palette {
    fn new(c: FileColors, win: &mut Window, cx: &mut App) -> Self {
        Self {
            colors: [
                c.foreground,
                c.background,
                c.marked,
                c.cursor,
                c.cursor_text,
            ]
            .map(|v| field(v.map(|n| format!("#{n:06X}")).unwrap_or_default(), win, cx)),
            inverse_cursor: c.inverse_cursor,
            inverse_selection: c.inverse_selection,
        }
    }
    fn value(&self, cx: &App) -> Result<FileColors, ()> {
        let mut out = FileColors {
            inverse_cursor: self.inverse_cursor,
            inverse_selection: self.inverse_selection,
            ..Default::default()
        };
        for (f, dst) in self.colors.iter().zip([
            &mut out.foreground,
            &mut out.background,
            &mut out.marked,
            &mut out.cursor,
            &mut out.cursor_text,
        ]) {
            let raw = f.read(cx).value();
            let text = raw.trim().trim_start_matches('#');
            if !text.is_empty() {
                if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(());
                }
                *dst = Some(u32::from_str_radix(text, 16).map_err(|_| ())?);
            }
        }
        Ok(out)
    }
}

struct StyleEditor {
    font: Entity<InputState>,
    size: Entity<InputState>,
    weight: Entity<InputState>,
    palettes: [Palette; 2],
    invalid: bool,
}
fn number(
    input: &Entity<InputState>,
    range: std::ops::RangeInclusive<u16>,
    cx: &App,
) -> Result<Option<u16>, ()> {
    let text = input.read(cx).value();
    if text.trim().is_empty() {
        return Ok(None);
    }
    text.trim()
        .parse::<u16>()
        .ok()
        .filter(|v| range.contains(v))
        .map(Some)
        .ok_or(())
}
impl StyleEditor {
    fn read_style(&self, cx: &App) -> Result<ColumnSettings, ()> {
        let family = self.font.read(cx).value().trim().to_owned();
        Ok(ColumnSettings {
            font_family: (!family.is_empty()).then_some(family),
            font_size: number(&self.size, 8..=48, cx)?,
            font_weight: number(&self.weight, 100..=900, cx)?,
            light: self.palettes[0].value(cx)?,
            dark: self.palettes[1].value(cx)?,
            ..Default::default()
        })
    }
}
impl Render for StyleEditor {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut form = div()
            .max_h(win.viewport_size().height * 0.55)
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .text_color(if self.invalid {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(label("settings.style.format")),
            );
        for (key, f) in [
            ("font.family", &self.font),
            ("font.pixels", &self.size),
            ("font.weight", &self.weight),
        ] {
            form = form.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(rems(9.)).child(label(key)))
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(f).id(key).small().aria_label(label(key))),
                    ),
            );
        }
        form =
            form.child(
                div().flex().gap_2().child(div().w(rems(9.))).children(
                    ["theme.light", "theme.dark"].map(|k| div().flex_1().child(label(k))),
                ),
            );
        for (ix, key) in COLORS.iter().enumerate() {
            form = form.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(rems(9.)).child(label(key)))
                    .children(self.palettes.iter().enumerate().map(|(i, p)| {
                        div().flex_1().child(
                            Input::new(&p.colors[ix])
                                .small()
                                .id(("rgb", ix * 2 + i))
                                .aria_label(label(key)),
                        )
                    })),
            );
        }
        form.child(div().flex().gap_2().child(div().w(rems(9.))).children(
            self.palettes.iter().enumerate().map(|(i, p)| {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Checkbox::new(("inverse-cursor", i))
                            .label(label("settings.style.solid_cursor"))
                            .checked(p.inverse_cursor)
                            .on_change(cx.listener(move |s, v, _, cx| {
                                s.palettes[i].inverse_cursor = *v;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new(("inverse-mark", i))
                            .label(label("settings.style.solid_mark"))
                            .checked(p.inverse_selection)
                            .on_change(cx.listener(move |s, v, _, cx| {
                                s.palettes[i].inverse_selection = *v;
                                cx.notify();
                            })),
                    )
            }),
        ))
    }
}
impl Preferences {
    pub(super) fn style_dialog(&self, win: &mut Window, cx: &mut Context<Self>) {
        let s = self.columns();
        let owner = cx.weak_entity();
        let form = cx.new(|cx| StyleEditor {
            font: field(s.font_family.unwrap_or_default(), win, cx),
            size: field(
                s.font_size.map(|n| n.to_string()).unwrap_or_default(),
                win,
                cx,
            ),
            weight: field(
                s.font_weight.map(|n| n.to_string()).unwrap_or_default(),
                win,
                cx,
            ),
            palettes: [s.light, s.dark].map(|p| Palette::new(p, win, cx)),
            invalid: false,
        });
        win.open_alert_dialog(cx, move |d, win, _| {
            let form = form.clone();
            let owner = owner.clone();
            d.confirm()
                .title(label("settings.style.title"))
                .width((win.viewport_size().width - px(32.)).min(px(620.)))
                .footer(commands::buttons("common.apply"))
                .child(form.clone())
                .on_ok(move |_, _, cx| {
                    let Ok(next) = form.read(cx).read_style(cx) else {
                        form.update(cx, |s, cx| {
                            s.invalid = true;
                            cx.notify();
                        });
                        return false;
                    };
                    let _ = owner.update(cx, |s, cx| {
                        s.draft.edit_columns(s.current.then_some(s.pane), |o| {
                            o.font_family = next.font_family.clone();
                            o.font_size = next.font_size;
                            o.font_weight = next.font_weight;
                            o.light = next.light;
                            o.dark = next.dark;
                        });
                        cx.notify();
                    });
                    true
                })
        });
    }
}
