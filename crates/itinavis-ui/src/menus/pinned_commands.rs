use super::*;
use gpui_kit::component::{Icon, menu::ContextMenuExt};
use itinavis_ui_components::strip::{scroll_strip, strip_scrollbar, strip_shadows};

// Reserve room for dragging the window. Individual commands get their natural
// width, capped only by the viewport when the caption itself is too long.
const CAPTION_DRAG: f32 = 2.;
fn captions(names: &[String]) -> Vec<&str> {
    let leaf = |s: &String| s.rsplit('/').next().unwrap_or_default().to_owned();
    let mut counts = BTreeMap::<String, usize>::new();
    for name in names {
        *counts.entry(leaf(name)).or_default() += 1;
    }
    names
        .iter()
        .map(|name| {
            let short = name.rsplit('/').next().unwrap_or(name);
            if counts[short] > 1 {
                name.as_str()
            } else {
                short
            }
        })
        .collect()
}

#[::core::prelude::v1::test]
fn pinned_command_captions_disambiguate_only_other_pins() {
    assert_eq!(
        captions(&["Default/SomeCommand".into(), "Extended/Other".into()]),
        ["SomeCommand", "Other"]
    );
    assert_eq!(
        captions(&[
            "Default/SomeCommand".into(),
            "Team/Extended/SomeCommand".into(),
            "Other".into()
        ]),
        ["Default/SomeCommand", "Team/Extended/SomeCommand", "Other"]
    );
}

impl Workspace {
    pub(super) fn render_pinned_commands(
        &self,
        row: Div,
        variant: ButtonCustomVariant,
        cx: &Context<Self>,
    ) -> Div {
        let names = self.pinned_commands(cx);
        if names.is_empty() {
            return row;
        }
        let entries: Vec<_> = captions(&names)
            .into_iter()
            .zip(&names)
            .map(|(caption, name)| {
                let (tooltip, color) = self.pinned_appearance(name, cx);
                (name.clone(), caption.to_owned(), tooltip, color)
            })
            .collect();
        let owner = cx.weak_entity();
        let scroll = self.menus.pinned_scroll.clone();
        let hovered = self.menus.pinned_hover;
        row.child(
            container_query(move |size, win, _| {
                let rem = win.rem_size();
                let room = (size.width - rem * CAPTION_DRAG)
                    .max(rem * 2.5)
                    .min(size.width);
                let mut width = px(0.);
                let mut buttons = div()
                    .id("pinned-commands")
                    .test_support()
                    .block_mouse_except_scroll()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap_1()
                    .overflow_x_scroll()
                    .track_scroll(&scroll);
                for (name, caption, tooltip, color) in entries {
                    let click = owner.clone();
                    let context = owner.clone();
                    let menu_name = name.clone();
                    let button_width =
                        (bars::caption_width(win, &caption, rem * 0.875, FontWeight::NORMAL)
                            + rem * 2.35)
                            .min(room);
                    width += button_width + rem * 0.25;
                    buttons = buttons.child(
                        div()
                            .id(SharedString::from(format!("pinned-menu-{name}")))
                            .flex_none()
                            .w(button_width)
                            .child(
                                Button::new(SharedString::from(format!("pinned-command-{name}")))
                                    .custom(variant)
                                    .small()
                                    .compact()
                                    .w_full()
                                    .min_w_0()
                                    .icon(
                                        Icon::new(assets::IconName::SquarePlay)
                                            .when_some(color, |i, c| i.text_color(c)),
                                    )
                                    .label(caption)
                                    .accessibility_label(name.clone())
                                    .when_some(tooltip, |b, t| b.tooltip(t))
                                    .on_click(move |_, win, cx| {
                                        let _ = click.update(cx, |w, cx| {
                                            w.run_pinned_command(&name, win, cx)
                                        });
                                    }),
                            )
                            .context_menu(move |menu, win, cx| {
                                Self::pinned_command_menu(&context, &menu_name, menu, win, cx)
                            }),
                    );
                }
                let overflow = width - rem * 0.25 > room;
                let wheel = scroll.clone();
                let state = owner.clone();
                let body = div()
                    .id("pinned-viewport")
                    .test_support()
                    .relative()
                    .flex_none()
                    .w(room)
                    .h_full()
                    .on_hover(move |over, _, cx| {
                        let _ = state.update(cx, |w, cx| {
                            if w.menus.pinned_hover != *over {
                                w.menus.pinned_hover = *over;
                                cx.notify();
                            }
                        });
                    })
                    .on_scroll(move |event: &ScrollEvent, win, cx| {
                        if scroll_strip(&wheel, event, win) {
                            cx.stop_propagation();
                            let _ = owner.update(cx, |_, cx| cx.notify());
                        }
                    })
                    .child(buttons.when(!overflow, |d| d.justify_end()))
                    .when(overflow, |d| {
                        d.child(strip_shadows(scroll.clone()))
                            .child(strip_scrollbar("pinned-scroll", &scroll, true, hovered))
                    });
                div().size_full().flex().justify_end().child(body)
            })
            .h_6()
            .flex_1()
            .min_w(rems(2.5)),
        )
        .child(
            div()
                .id("pinned-commands-divider")
                .test_support()
                .flex_shrink_0()
                .mx_1()
                .w(px(1.))
                .h_4()
                .bg(cx.theme().foreground.opacity(0.28)),
        )
    }
}
