//! FileManager1 exposes desktop actions, not a menu widget. Keep the pane
//! commands below them so they remain available without a session bus.
use super::*;
use url::Url;

const MANAGER: &str = "org.freedesktop.FileManager1";

pub(crate) async fn request(method: &str, uris: &[String]) -> zbus::Result<zbus::Message> {
    let bus = zbus::Connection::session().await?;
    bus.call_method(
        Some(MANAGER),
        "/org/freedesktop/FileManager1",
        Some(MANAGER),
        method,
        &(uris, ""),
    )
    .await
}

impl FileContextMenu for FilePane {
    fn desktop_actions(
        &self,
        mut menu: PopupMenu,
        path: Option<&Path>,
        cx: &Context<Self>,
    ) -> PopupMenu {
        if !self.use_system_menu() {
            return menu;
        }
        let folder = &self.folder.path;
        let (caption, method, paths) = match path {
            Some(p) => (
                "files.reveal_desktop",
                "ShowItems",
                self.menu_paths(Some(p)),
            ),
            None => ("files.open_desktop", "ShowFolders", vec![folder.as_path()]),
        };
        let Some(uris) = paths
            .iter()
            .map(|p| Url::from_file_path(p).ok().map(String::from))
            .collect::<Option<Vec<_>>>()
        else {
            return menu;
        };
        if uris.is_empty() {
            return menu;
        }
        let uris = Arc::new(uris);
        for (key, method) in [
            (caption, method),
            ("properties.title", "ShowItemProperties"),
        ] {
            let uris = uris.clone();
            let owner = cx.weak_entity();
            let folder = folder.clone();
            menu = menu.item(
                crate::shortcut::file_menu_item(key, "").on_click(move |_, _, cx| {
                    let uris = uris.clone();
                    let folder = folder.clone();
                    let owner = owner.clone();
                    let request = cx
                        .background_executor()
                        .spawn(async move { request(method, &uris).await });
                    cx.spawn(async move |cx| {
                        if request.await.is_err() {
                            let _ = owner.update(cx, |pane, cx| {
                                if pane.folder.path == folder && pane.use_system_menu() {
                                    if method == "ShowItemProperties" {
                                        pane.error = Some(label("properties.failed"));
                                        cx.notify();
                                    } else {
                                        cx.open_with_system(&folder);
                                    }
                                }
                            });
                        }
                    })
                    .detach();
                }),
            );
        }
        menu.separator()
    }
}
