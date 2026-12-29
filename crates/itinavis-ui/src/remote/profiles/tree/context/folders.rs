use super::*;

impl Manager {
    pub(in crate::remote::profiles::tree) fn folder_actions(
        mut menu: PopupMenu,
        owner: &WeakEntity<Self>,
        path: &str,
        busy: bool,
        cx: &App,
    ) -> PopupMenu {
        let Some(manager) = owner.upgrade() else {
            return menu;
        };
        let m = manager.read(cx);
        let store = m.store.read(cx);
        let profiles = m.action_profiles(&Target::Group(path.to_owned()), store);
        for (launch, key) in [
            (Launch::Folder, "server.actions.tabs"),
            (Launch::Window, "server.actions.window"),
            (Launch::Group, "server.actions.group"),
        ] {
            if profiles
                .iter()
                .any(|p| launch.mode(p, &store.data).is_some())
            {
                let folder = Target::Group(path.to_owned());
                menu = menu.item(
                    action(owner, key, move |m, win, cx| {
                        m.launch_selection(launch, &folder, win, cx)
                    })
                    .disabled(busy),
                );
            }
        }
        let menu = Self::creation_items(menu.separator(), owner, path, busy, cx);
        let mut menu = menu.separator();
        for (cut, key) in [(true, "server.actions.cut"), (false, "server.actions.copy")] {
            let folder = path.to_owned();
            menu = menu.item(
                action(owner, key, move |m, _, cx| m.copy_folder(&folder, cut, cx)).disabled(busy),
            );
        }
        let folder = path.to_owned();
        menu = menu.item(action(
            owner,
            "server.actions.copy_path",
            move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(folder.clone())),
        ));
        let folder = path.to_owned();
        menu = menu.item(
            action(owner, "common.rename", move |m, win, cx| {
                m.rename_row(Target::Group(folder.clone()), win, cx)
            })
            .disabled(busy),
        );
        if profiles.iter().any(|p| !p.unavailable()) && Self::desktop_shortcuts_supported() {
            let folder = Target::Group(path.to_owned());
            menu = menu.item(
                action(owner, "server.actions.shortcuts", move |m, win, cx| {
                    m.create_shortcuts(&folder, win, cx)
                })
                .disabled(busy),
            );
        }
        if profiles
            .iter()
            .any(|p| !matches!(p.storage, Some(Storage::Unavailable(_))))
        {
            let folder = Target::Group(path.to_owned());
            menu = menu.item(
                action(owner, "server.actions.export", move |m, win, cx| {
                    m.export_selection(&folder, win, cx)
                })
                .disabled(busy),
            );
        }
        if enabled(Plugin::Import) {
            menu = menu.item(
                action(owner, "legacy.xml.title", |m, win, cx| {
                    m.open_legacy(legacy::Source::Xml, win, cx)
                })
                .disabled(busy),
            );
        }
        let folder = path.to_owned();
        menu.item(
            action(owner, "server.actions.properties", move |m, win, cx| {
                m.folder_properties(&folder, win, cx)
            })
            .disabled(busy),
        )
    }
}
