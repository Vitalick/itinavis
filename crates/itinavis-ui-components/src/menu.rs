use crate::Button;
use gpui::*;
use gpui_kit::component::{menu::PopupMenu, popover::Popover};

/// A choice button with the same opening motion as the main and drive menus.
pub trait DropdownMenu: Sized {
    fn dropdown_menu(
        self,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Popover {
        self.dropdown_menu_with_anchor(Anchor::TopLeft, build)
    }
    fn dropdown_menu_with_anchor(
        self,
        anchor: Anchor,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Popover;
}

struct OpenSelector {
    menu: Entity<PopupMenu>,
    _dismiss: Subscription,
}

impl DropdownMenu for Button {
    fn dropdown_menu_with_anchor(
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
            crate::motion::opening(),
            move |d, t| d.opacity(t).top(px(offset * (1. - t))),
        )
        .into_any_element()
}
