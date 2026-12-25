use super::*;
use itinavis_ui_components::DropdownMenu;

const BUTTON: f32 = 8.;
const DROPDOWN: f32 = 2.75;
const GAP: f32 = 0.25;
const CAPTION_DRAG: f32 = 2.;

fn caption(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

fn visible_commands(names: &[String], width: Pixels, win: &Window) -> usize {
    let rem = win.rem_size();
    let mut room = width - rem * CAPTION_DRAG;
    for (index, name) in names.iter().enumerate() {
        let text = bars::caption_width(win, caption(name), rem * 0.875, FontWeight::NORMAL);
        // The icon, inner gap and horizontal padding add two rems.
        let button = (text + rem * 2.).min(rem * BUTTON);
        let reserve = if index + 1 < names.len() {
            rem * (DROPDOWN + GAP)
        } else {
            px(0.)
        };
        if button + reserve > room {
            return index;
        }
        room -= button + rem * GAP;
    }
    names.len()
}

impl Workspace {
    pub(super) fn render_pinned_commands(
        &self,
        row: Div,
        variant: ButtonCustomVariant,
        cx: &Context<Self>,
    ) -> Div {
        let mut names = self.pinned_commands(cx);
        if names.is_empty() {
            return row;
        }
        let maximum = CAPTION_DRAG + (BUTTON + GAP) * names.len() as f32;
        let owner = cx.weak_entity();
        // The remaining width accounts for the native window controls, the
        // localized menu, update notices and the other title bar actions.
        row.child(
            container_query(move |size, win, _| {
                let mut buttons = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_1();
                let overflow = names.split_off(visible_commands(&names, size.width, win));
                for name in names {
                    let owner = owner.clone();
                    buttons = buttons.child(
                        Button::new(SharedString::from(format!("pinned-command-{name}")))
                            .occlude()
                            .custom(variant)
                            .small()
                            .compact()
                            .max_w(rems(BUTTON))
                            .icon(assets::IconName::SquarePlay)
                            .label(caption(&name).to_owned())
                            .accessibility_label(name.clone())
                            .tooltip(name.clone())
                            .on_click(move |_, win, cx| {
                                let _ =
                                    owner.update(cx, |w, cx| w.run_pinned_command(&name, win, cx));
                            }),
                    );
                }
                if overflow.is_empty() {
                    return buttons;
                }
                let menu = Button::new("pinned-commands-menu")
                    .custom(variant)
                    .small()
                    .compact()
                    .w(rems(DROPDOWN))
                    .px_1()
                    .icon(assets::IconName::SquarePlay)
                    .dropdown_caret(true)
                    .accessibility_label(label("snippet.library"))
                    .tooltip(label("snippet.library"))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, win, _| {
                        menu = menu
                            .accessibility_label(label("snippet.library"))
                            .scrollable(true)
                            .max_w((win.rem_size() * 33.).min(win.viewport_size().width - px(16.)))
                            .max_h((win.viewport_size().height - win.rem_size() * 3.).max(px(64.)));
                        for name in &overflow {
                            let owner = owner.clone();
                            let name = name.clone();
                            menu = menu.item(
                                PopupMenuItem::new(name.clone())
                                    .icon(assets::IconName::SquarePlay)
                                    .on_click(move |_, win, cx| {
                                        let _ = owner.update(cx, |w, cx| {
                                            w.run_pinned_command(&name, win, cx);
                                        });
                                    }),
                            );
                        }
                        menu
                    });
                // The popover around the button handles the press. Block the caption
                // behind that entire trigger so Windows does not start a window drag.
                buttons.child(div().occlude().child(menu))
            })
            .h_6()
            .flex_1()
            .min_w(rems(DROPDOWN))
            .max_w(rems(maximum)),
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
