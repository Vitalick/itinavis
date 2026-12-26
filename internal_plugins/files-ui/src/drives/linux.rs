use super::*;
use url::Url;

mod gio;

impl DriveDesktop for FilePane {
    fn show_drive_context(
        &mut self,
        target: &DriveTarget,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DriveTarget::Volume(root) = target else {
            return;
        };
        let root = root.as_path();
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
}
impl FilePane {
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
