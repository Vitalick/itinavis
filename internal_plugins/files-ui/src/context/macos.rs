//! Itinavis renders its own commands. Only Finder can present a Finder menu.
use super::*;
use gpui_kit::component::WindowExt;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSURL};

mod access;
pub use access::finder_access_buttons;

fn show_in_finder(paths: &[PathBuf]) -> bool {
    // Never interpolate a path into JavaScript. Finder must confirm the same
    // selection before requesting the context menu, including for a single volume.
    !paths.is_empty()
        && paths
            .iter()
            .all(|p| p.is_absolute() && p.to_str().is_some())
        && std::process::Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", include_str!("finder.js"), "--"])
            .args(paths)
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"shown")
}

impl FilePane {
    pub(crate) fn request_finder_menu(
        &self,
        paths: Vec<PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let job = cx.background_spawn(async move { show_in_finder(&paths) });
        cx.spawn_in(win, async move |owner, cx| {
            if job.await {
                return;
            }
            let _ = owner.update_in(cx, |_, win, cx| {
                win.open_dialog(cx, |dialog, _, _| {
                    let message = label("settings.context_menu.failed");
                    dialog
                        .title(label("settings.context_menu.finder"))
                        .child(
                            div()
                                .id("finder-menu-error")
                                .role(Role::Status)
                                .aria_label(message.clone())
                                .child(message),
                        )
                        .child(finder_access_buttons())
                });
            });
        })
        .detach();
    }

    pub(super) fn finder_menu(
        &self,
        path: Option<&Path>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // A click on blank space has no selected Finder item. Never target
        // the enclosing directory with file operations in its place.
        let Some(path) = path else { return false };
        let paths = self
            .menu_paths(Some(path))
            .into_iter()
            .map(Path::to_owned)
            .collect();
        self.request_finder_menu(paths, win, cx);
        true
    }

    pub(crate) fn mac_file_actions(
        &self,
        mut menu: PopupMenu,
        path: &Arc<Path>,
        marks: &Arc<HashSet<PathBuf>>,
        cx: &Context<Self>,
    ) -> PopupMenu {
        if !self.folder.source.local_staging()
            || self.folder.source.is_remote()
            || self.nested_map_selection()
        {
            return menu;
        }
        let single = self.has_single_selection()
            && (self.marked.is_empty() || self.marked.contains(&**path));
        for key in [
            "properties.title",
            "files.reveal_finder",
            "settings.context_menu.open",
        ] {
            let item = if key == "properties.title" {
                menu_item(label(key), "Alt+Enter", None).disabled(!single)
            } else {
                PopupMenuItem::new(label(key))
            };
            let owner = cx.weak_entity();
            let target = path.clone();
            let marks = marks.clone();
            menu = menu.item(item.on_click(move |_, win, cx| {
                let _ = owner.update(cx, |pane, cx| {
                    if !pane.ready()
                        || pane.folder.source.is_remote()
                        || !pane.folder.source.local_staging()
                        || pane.current().is_none_or(|entry| entry.path != *target)
                        || pane.marked != *marks
                    {
                        return;
                    }
                    match key {
                        "properties.title" => cx.emit(PaneEvent::Properties),
                        "files.reveal_finder" => {
                            if let Some(urls) = pane
                                .menu_paths(Some(&target))
                                .into_iter()
                                .map(NSURL::from_file_path)
                                .collect::<Option<Vec<_>>>()
                            {
                                NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(
                                    &NSArray::from_retained_slice(&urls),
                                );
                            }
                        }
                        _ => {
                            pane.finder_menu(Some(&target), win, cx);
                        }
                    }
                });
            }));
        }
        menu
    }
}

#[cfg(test)]
mod tests {
    use super::{PaneOptions, PathBuf, show_in_finder};

    #[test]
    fn finder_menu_requires_an_explicit_choice() {
        let options: PaneOptions = serde_json::from_str("{}").unwrap();
        assert!(!options.system_context_menu);
        let options: PaneOptions = serde_json::from_str(r#"{"system_context_menu":true}"#).unwrap();
        assert!(options.system_context_menu);
        assert!(!show_in_finder(&[]));
        assert!(!show_in_finder(&[PathBuf::from("relative")]));
    }

    #[test]
    fn finder_menu_targets_only_the_confirmed_selection_in_each_view() {
        // Run the shipping script with local doubles for both applications.
        // No real Finder windows, keystrokes or permission requests.
        let script = concat!(
            "function withFinder(Application, $, delay, Ref) {\n",
            include_str!("finder.js"),
            "\nreturn run;\n}\n",
            include_str!("macos/finder_test.js")
        );
        let out = std::process::Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", script])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout.trim_ascii(), b"ok");
    }
}
