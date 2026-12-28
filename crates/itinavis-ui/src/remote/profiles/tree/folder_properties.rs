//! Folder properties use the whole branch, independently of the filter and marks.
use super::*;

struct FolderSummary {
    servers: usize,
    subfolders: usize,
    ssh: usize,
}

impl FolderSummary {
    fn new(data: &Catalog, path: &str) -> Self {
        let profiles = data
            .profiles
            .iter()
            .filter(|p| group_contains(path, &p.group));
        Self {
            servers: profiles.clone().count(),
            subfolders: data
                .groups
                .iter()
                .filter(|p| *p != path && group_contains(path, p))
                .count(),
            ssh: profiles
                .filter(|p| p.storage.is_none() && !p.unavailable())
                .count(),
        }
    }
}

impl Manager {
    pub(in crate::remote::profiles) fn folder_properties(
        &self,
        path: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let path = path.to_owned();
        win.open_dialog(cx, move |dialog, win, cx| {
            let Some(manager) = owner.upgrade() else {
                return dialog;
            };
            let store = manager.read(cx).store.read(cx);
            let summary = FolderSummary::new(&store.data, &path);
            let readonly = store.busy || store.path.is_none() || !store.data.groups.contains(&path);
            let field = |key: &'static str, number: usize| {
                div()
                    .flex()
                    .justify_between()
                    .gap_3()
                    .child(label(key))
                    .child(
                        div()
                            .id(key)
                            .test_support()
                            .role(Role::Label)
                            .aria_label(number.to_string())
                            .child(number.to_string()),
                    )
            };
            let edit = owner.clone();
            let folder = path.clone();
            dialog
                .title(label("server.folder.properties"))
                .width((win.rem_size() * 27.).min(win.viewport_size().width - px(24.)))
                .child(
                    div()
                        .id("folder-location")
                        .test_support()
                        .role(Role::Label)
                        .aria_label(path.clone())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(path.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(field("server.folder.subfolders", summary.subfolders))
                        .child(field("server.folder.total", summary.servers))
                        .child(field("server.folder.ssh", summary.ssh)),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("server.folder.hint")),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("folder-edit")
                                .label(label("server.folder.edit"))
                                .icon(assets::IconName::Pencil)
                                .disabled(readonly || summary.ssh == 0)
                                .on_click(move |_, win, cx| {
                                    let folder = folder.clone();
                                    win.close_dialog(cx);
                                    let _ = edit.update(cx, |m, cx| {
                                        if let Some(editor) =
                                            m.open_editor(None, Page::Batch, win, cx)
                                        {
                                            editor.update(cx, |form, cx| {
                                                form.batch_folder = Some(folder);
                                                cx.notify();
                                            });
                                        }
                                    });
                                }),
                        )
                        .child(
                            Button::new("folder-close")
                                .label(label("ssh.access.close"))
                                .on_click(|_, win, cx| win.close_dialog(cx)),
                        ),
                )
        });
    }
}
