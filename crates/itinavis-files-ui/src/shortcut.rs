use super::*;
use gpui_kit::component::{menu::PopupMenu, popover::Popover};

/// A choice button with the same opening motion as the main and drive menus.
pub trait SelectorMenu {
    fn selector_menu(
        self,
        anchor: Anchor,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Popover;
}

struct OpenSelector {
    menu: Entity<PopupMenu>,
    _dismiss: Subscription,
}

impl SelectorMenu for Button {
    fn selector_menu(
        mut self,
        anchor: Anchor,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Popover {
        let id = SharedString::from(format!("selector:{:?}", self.interactivity().element_id));
        Popover::new(id)
            .trigger(self)
            .anchor(anchor)
            .appearance(false)
            .overlay_closable(false)
            .content(move |_, win, cx| {
                // Only the open popover renders this state. Retain the focused menu
                // across animation frames and rebuild its choices on the next open.
                let host = cx.weak_entity();
                let open = win.use_keyed_state(("choices", cx.entity_id()), cx, |win, cx| {
                    let menu = PopupMenu::build(win, cx, &build);
                    let dismiss =
                        cx.subscribe_in(&menu, win, move |_, _, _: &DismissEvent, win, cx| {
                            let _ = host.update(cx, |state, cx| state.dismiss(win, cx));
                        });
                    menu.focus_handle(cx).focus(win, cx);
                    OpenSelector {
                        menu,
                        _dismiss: dismiss,
                    }
                });
                menu_panel(&open.read(cx).menu, anchor, true)
            })
    }
}

/// Slide away from the trigger as the menu fades in. GPUI skips the motion
/// when requested by the system. Keep the same key until this menu closes.
pub fn menu_panel(menu: &Entity<PopupMenu>, anchor: Anchor, animate: bool) -> AnyElement {
    let panel = div().relative().occlude().child(menu.clone());
    if !animate {
        return panel.into_any_element();
    }
    let offset = match anchor {
        Anchor::BottomLeft | Anchor::BottomRight | Anchor::BottomCenter => 6.,
        _ => -6.,
    };
    panel
        .with_animation(
            ("menu-enter", menu.entity_id()),
            Animation::new(Duration::from_millis(125)).with_easing(|t| 1. - (1. - t).powi(3)),
            move |d, t| d.top(px(offset * (1. - t))).opacity(t),
        )
        .into_any_element()
}

/// A flexible title column keeps badges aligned even for disabled commands.
pub fn menu_item(caption: String, key: &str, reason: Option<String>) -> PopupMenuItem {
    let id = SharedString::from(format!("shortcut-{key}"));
    let key = SharedString::from(itinavis::shortcut(key));
    let mut name = caption.clone();
    if !key.is_empty() {
        name.push_str(&format!(" ({key})"));
    }
    if let Some(reason) = &reason {
        name.push_str(&format!(" · {reason}"));
    }
    let disabled = reason.is_some();
    PopupMenuItem::element(move |win, cx| {
        let theme = cx.theme();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_3()
            .pr_1()
            .id(SharedString::from(format!("menu-item-{caption}")))
            .when_some(reason.clone(), |d, text| {
                d.tooltip(move |win, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(win, cx)
                })
            })
            .child(div().flex_1().min_w_0().truncate().child(caption.clone()))
            .when(!key.is_empty(), |d| {
                d.child(
                    div()
                        .id(id.clone())
                        .test_support()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(win.rem_size() * 1.65)
                        .h(win.rem_size() * 1.32)
                        .px_1p5()
                        .rounded_sm()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.muted)
                        .text_color(if disabled {
                            theme.muted_foreground
                        } else {
                            theme.foreground
                        })
                        .text_xs()
                        .whitespace_nowrap()
                        .child(key.clone()),
                )
            })
    })
    .accessibility_label(name)
    .disabled(disabled)
}
