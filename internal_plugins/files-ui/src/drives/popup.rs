//! Keep the drive picker focused beneath an Itinavis context menu.
use super::*;

impl FilePane {
    pub(crate) fn desktop_drive_popup(&self, body: Div, cx: &App) -> Div {
        body.when_some(self.drives.desktop.as_ref(), |body, (at, menu, _)| {
            let popup = deferred(
                anchored()
                    .position(*at)
                    .anchor(Anchor::TopLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu_panel(menu, Anchor::TopLeft, false)),
            )
            .with_priority(gpui_kit::base::layer_priority(
                gpui_kit::base::POPUP_PRIORITY + 1,
            ));
            // X11 gives the picker its own surface. Paint its child above
            // that surface, even when the pointer lies outside the window.
            if self.drives.popup.is_some() && gpui_kit::base::popups_beyond_window(cx) {
                body.child(popup.beyond_window())
            } else {
                body.child(popup)
            }
        })
    }

    pub(super) fn show_desktop_menu(
        &mut self,
        at: Point<Pixels>,
        items: impl FnOnce(PopupMenu) -> PopupMenu,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = PopupMenu::build(win, cx, |mut menu, _, cx| {
            if let Some(origin) = &self.drives.popup {
                menu = menu.action_context(origin.menu.focus_handle(cx));
            }
            items(menu)
        });
        let dismiss = cx.subscribe(&menu, |p, menu, _: &DismissEvent, cx| {
            if p.drives
                .desktop
                .as_ref()
                .is_some_and(|(_, shown, _)| shown == &menu)
            {
                p.drives.desktop = None;
                if p.drives.popup.is_none() {
                    cx.emit(PaneEvent::FocusList);
                }
                cx.notify();
            }
        });
        menu.focus_handle(cx).focus(win, cx);
        self.drives.desktop = Some((at, menu, dismiss));
        cx.notify();
    }
}
