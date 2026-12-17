//! User-invoked extensions. Untrusted response text is never interpreted as
//! a command, URL or destination. Providers never receive remote credentials.
use super::*;
use gpui_kit::component::scroll::ScrollableElement;
use itinavis_plugins::registry;
use std::io;

impl Workspace {
    pub(crate) fn addon_ready(&self, addon: &itinavis_plugins::Addon, cx: &App) -> bool {
        matches!(addon.kind.as_str(), "interface" | "terminal" | "filesystem")
            || (self.addon_file_available(cx)
                && self
                    .active_pane(cx)
                    .selected_file_path()
                    .is_some_and(|p| addon.matches_path(p)))
    }
    pub(crate) fn run_addon(&mut self, id: &str, win: &mut Window, cx: &mut Context<Self>) {
        let Some(addon) = registry()
            .addons()
            .iter()
            .find(|a| a.id == id && a.can_launch())
        else {
            return;
        };
        let title = addon.name(self.settings.language).to_owned();
        let path = self
            .addon_file_available(cx)
            .then(|| self.active_pane(cx).selected_file_path().map(PathBuf::from))
            .flatten();
        if matches!(addon.kind.as_str(), "archive" | "content" | "viewer")
            && path.as_ref().is_none_or(|file| !addon.matches_path(file))
        {
            self.notice = Some(format!("{} · {}", title, label("plugins.file_required")));
            cx.notify();
            return;
        }
        match addon.kind.as_str() {
            "terminal" => self.addon_terminal(addon, win, cx),
            "filesystem" | "archive" => {
                let result = if addon.kind == "archive" {
                    let Some(path) = path else { return };
                    let file = self.active_pane(cx).folder().at(path.clone());
                    itinavis_files::addon::open_archive(addon.clone(), file, path, None)
                } else {
                    itinavis_files::addon::open(addon.clone(), None)
                };
                match result {
                    Ok(folder) if addon.kind == "archive" => {
                        let origin = self.active_pane(cx).folder().clone();
                        self.update_pane(cx, |pane, cx| pane.enter_archive(&origin, folder, cx));
                    }
                    Ok(folder) => {
                        if self.files.is_empty() {
                            self.first_tab(folder, win, cx);
                        } else {
                            self.create_tab(self.active, Some(folder), win, cx);
                        }
                        if let Some(slot) = self.files.get_mut(&self.active) {
                            slot.title = Some(title);
                        }
                    }
                    Err(e) => {
                        self.notice =
                            Some(format!("{} · {title} · {e}", label("plugins.addon_error")));
                        cx.notify();
                    }
                }
            }
            "viewer" => {
                if let Some(viewer) = path.and_then(|path| ViewerPlugin::from_addon(addon, &path)) {
                    if viewer.is_preview() {
                        self.show_preview(Some(viewer), cx);
                    } else if let Some(file) = self.active_pane(cx).selected_file() {
                        self.open_file_plugin(file, viewer, win, cx);
                    }
                }
            }
            "content" | "interface" => {
                // A menu command is one operation of an interface extension.
                let op = if addon.kind == "interface" {
                    "menu"
                } else {
                    "content"
                };
                let job = cx.background_spawn(async move {
                    let request = serde_json::json!({"op":op,"path":path});
                    let output = addon.invoke(request, 256 * 1024)?;
                    String::from_utf8(output)
                        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
                });
                cx.spawn_in(win, async move |owner, cx| {
                    let result = job.await;
                    let _ = owner.update_in(cx, |_, win, cx| {
                        let text = result.unwrap_or_else(|e| {
                            format!("{} · {title} · {e}", label("plugins.addon_error"))
                        });
                        win.open_alert_dialog(cx, move |dialog, win, _| {
                            dialog.title(title.clone()).child(
                                div()
                                    .max_h(win.viewport_size().height * 0.6)
                                    .overflow_y_scrollbar()
                                    .text_sm()
                                    .child(text.clone()),
                            )
                        });
                    });
                })
                .detach();
            }
            _ => {}
        }
    }
}
