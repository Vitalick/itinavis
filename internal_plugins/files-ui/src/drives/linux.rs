use super::*;
#[cfg(target_os = "linux")]
use url::Url;

#[cfg(target_os = "linux")]
mod gio;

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

#[cfg(target_os = "linux")]
impl FilePane {
    pub(super) fn show_drive_context(
        &mut self,
        root: &Path,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drive) = self.drives.items.iter().find(|d| d.root == root).cloned() else {
            return;
        };
        if self.drives.monitor.is_none() {
            return;
        }
        let picker = self.drives.picker_id();
        self.drives.desktop = None;
        let at = win.mouse_position();
        let root = root.to_owned();
        let job = cx.background_spawn(async move { gio::actions(&root) });
        cx.notify();
        cx.spawn_in(win, async move |owner, cx| {
            let actions = job.await;
            let _ = owner.update_in(cx, |pane, win, cx| {
                if !win.is_window_active()
                    || pane.drives.picker_id() != picker
                    || !pane
                        .drives
                        .items
                        .iter()
                        .any(|d| catalog::same_mount(d, &drive))
                {
                    return;
                }
                pane.show_desktop_menu(
                    at,
                    |mut menu| {
                        menu = menu.label(drive.root.to_string_lossy().into_owned());
                        for action in [
                            gio::Action::Open,
                            gio::Action::CopyPath,
                            gio::Action::Properties,
                        ]
                        .into_iter()
                        .chain(actions)
                        {
                            let drive = drive.clone();
                            let owner = owner.clone();
                            menu = menu.item(PopupMenuItem::new(label(action.key())).on_click(
                                move |_, _, cx| {
                                    let _ = owner.update(cx, |pane, cx| {
                                        pane.close_drive_picker(picker, cx);
                                        pane.run_drive_action(&drive, action.clone(), cx)
                                    });
                                },
                            ));
                        }
                        menu
                    },
                    win,
                    cx,
                );
            });
        })
        .detach();
    }

    fn run_drive_action(&mut self, drive: &Drive, action: gio::Action, cx: &mut Context<Self>) {
        if !self
            .drives
            .items
            .iter()
            .any(|d| catalog::same_mount(d, drive))
        {
            return;
        }
        match action {
            gio::Action::Open => cx.open_with_system(&drive.root),
            gio::Action::CopyPath => cx.write_to_clipboard(ClipboardItem::new_string(
                drive.root.to_string_lossy().into_owned(),
            )),
            gio::Action::Properties => {
                let Ok(uri) = Url::from_file_path(&drive.root) else {
                    return;
                };
                cx.spawn(async move |owner, cx| {
                    if crate::context::linux::request("ShowItemProperties", &[uri.into()])
                        .await
                        .is_err()
                    {
                        let _ = owner.update(cx, |pane, cx| {
                            pane.error = Some(label("properties.failed"));
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            _ => self.remove_volume(
                drive.clone(),
                move |drive| gio::remove(&drive.root, action),
                cx,
            ),
        }
    }
}
