//! The AppKit menu opens in Itinavis. Finder is only addressed by explicit
//! commands such as Show in Finder and Get Info.
use super::*;
use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSEvent, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSURL};
use std::{process::Command, ptr::NonNull};

pub(crate) mod native;
mod panels;
use native::{Action, Target};

fn file_urls(paths: &[PathBuf]) -> Option<Retained<NSArray<NSURL>>> {
    if paths.is_empty() || paths.iter().any(|p| !p.is_absolute()) {
        return None;
    }
    let urls = paths
        .iter()
        .map(NSURL::from_file_path)
        .collect::<Option<Vec<_>>>()?;
    Some(NSArray::from_retained_slice(&urls))
}

fn failed() -> String {
    label("settings.context_menu.failed")
}

// Pass file names as arguments, never as AppleScript source. Get Info opens
// the system inspector without changing Finder's selection.
const GET_INFO: &str = r#"on run paths
    repeat with p in paths
        set f to (POSIX file (contents of p)) as alias
        tell application "Finder" to open information window of f
    end repeat
end run"#;

fn inspect(paths: &[PathBuf]) -> Result<(), String> {
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", GET_INFO, "--"])
        .args(paths)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    if detail.contains("(-1743)") {
        return Err(label("settings.context_menu.info_denied"));
    }
    Err(format!("{} {}", failed(), detail.trim()))
}

impl FilePane {
    pub(super) fn macos_file_menu(
        &self,
        path: Option<&Path>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(path), Some(mtm)) = (path, MainThreadMarker::new()) else {
            return false;
        };
        let paths: Vec<_> = self
            .menu_paths(Some(path))
            .into_iter()
            .map(Path::to_owned)
            .collect();
        if paths.is_empty() || paths.iter().any(|p| !p.is_absolute()) {
            return false;
        }
        let folder = self.folder.path.clone();
        let marks = self.marked.clone();
        let path = path.to_owned();
        let writable = self.writable();
        let at = NSEvent::mouseLocation();
        let host = panels::Host::capture(mtm, at);
        // Tracking a menu and running a native alert both enter AppKit's event
        // loop. Don't hold a GPUI window or pane borrow across either call.
        cx.spawn_in(win, async move |owner, cx| {
            let Some(action) = native::choose(mtm, at, &paths, Target::Files { writable }) else {
                return;
            };
            let valid = |pane: &FilePane, path: &Path, paths: &[PathBuf]| {
                pane.ready()
                    && pane.folder.source.local_staging()
                    && !pane.folder.source.is_remote()
                    && pane.folder.path == folder
                    && pane.marked == marks
                    && !pane.nested_map_selection()
                    && pane.cursor_path() == Some(path)
                    && pane
                        .menu_paths(Some(path))
                        .iter()
                        .copied()
                        .eq(paths.iter().map(PathBuf::as_path))
            };
            if matches!(action, Action::QuickLook | Action::Share) {
                if owner
                    .update(cx, |p, _| valid(p, &path, &paths))
                    .unwrap_or(false)
                    && let (Some(host), Some(urls)) = (host, file_urls(&paths))
                {
                    host.present(urls, action == Action::Share);
                }
                return;
            }
            if action == Action::Rename {
                if !owner
                    .update(cx, |p, _| valid(p, &path, &paths) && p.writable())
                    .unwrap_or(false)
                {
                    return;
                }
                let Some(destination) = native::rename_destination(mtm, &path) else {
                    return;
                };
                let _ = owner.update(cx, |p, cx| {
                    if valid(p, &path, &paths) && p.writable() {
                        let refresh = if path == p.folder.path {
                            destination.clone()
                        } else {
                            p.folder.path.clone()
                        };
                        let job =
                            cx.background_spawn(async move { native::rename(&path, &destination) });
                        p.watch_mac_action(job, Some(refresh), cx);
                    }
                });
                return;
            }
            let _ = owner.update(cx, |p, cx| {
                if valid(p, &path, &paths) {
                    p.run_mac_action(action, paths, cx);
                }
            });
        })
        .detach();
        true
    }

    fn watch_mac_action(
        &self,
        job: Task<Result<(), String>>,
        refresh: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let folder = self.folder.path.clone();
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |p, cx| {
                if p.folder.path != folder {
                    return;
                }
                if p.ready()
                    && let Some(target) = refresh
                {
                    if result.is_ok() && target != folder {
                        p.go_to(target, cx);
                    } else {
                        p.reload(cx);
                    }
                }
                if let Err(message) = result {
                    p.error = Some(message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn run_mac_action(
        &mut self,
        action: Action,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(urls) = file_urls(&paths) else {
            return;
        };
        let ws = NSWorkspace::sharedWorkspace();
        match action {
            Action::Open => {
                for url in &*urls {
                    if !ws.openURL(&url) {
                        self.error = Some(failed());
                        cx.notify();
                        break;
                    }
                }
            }
            Action::OpenWith(app) => {
                if let Some(app) = NSURL::from_directory_path(app) {
                    ws.openURLs_withApplicationAtURL_configuration_completionHandler(
                        &urls,
                        &app,
                        &NSWorkspaceOpenConfiguration::configuration(),
                        None,
                    );
                }
            }
            Action::Reveal => ws.activateFileViewerSelectingURLs(&urls),
            Action::Info => {
                let job = cx.background_spawn(async move { inspect(&paths) });
                self.watch_mac_action(job, None, cx);
            }
            Action::Copy => cx.emit(PaneEvent::CopyLocalFiles(ExternalPaths(paths.into()))),
            Action::CopyPath => {
                let text = paths
                    .iter()
                    .map(|p| p.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\n");
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            Action::Trash | Action::Duplicate if self.writable() => {
                let (send, recv) = async_channel::bounded(1);
                let done = RcBlock::new(
                    move |_: NonNull<NSDictionary<NSURL, NSURL>>, error: *mut NSError| {
                        // SAFETY: AppKit supplies nil or a borrowed NSError valid for the callback.
                        let result = match unsafe { error.as_ref() } {
                            Some(e) => Err(e.localizedDescription().to_string()),
                            None => Ok(()),
                        };
                        let _ = send.try_send(result);
                    },
                );
                if action == Action::Trash {
                    ws.recycleURLs_completionHandler(&urls, Some(&done));
                } else {
                    ws.duplicateURLs_completionHandler(&urls, Some(&done));
                }
                let job = cx.background_spawn(async move {
                    recv.recv().await.unwrap_or_else(|_| Err(failed()))
                });
                let folder = &self.folder.path;
                let refresh = if action == Action::Trash && paths.first() == Some(folder) {
                    folder.parent().unwrap_or(folder).to_owned()
                } else {
                    folder.clone()
                };
                self.watch_mac_action(job, Some(refresh), cx);
            }
            // The caller handles window-bound actions and volume removal.
            Action::Rename
            | Action::Share
            | Action::QuickLook
            | Action::Eject
            | Action::Trash
            | Action::Duplicate => {}
        }
    }
}

impl FileContextMenu for FilePane {
    const COPY_LOCAL_FILES: bool = true;

    fn show_system_menu(
        &self,
        path: Option<&Path>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.macos_file_menu(path, win, cx)
    }

    fn app_bundle(&self, entry: &Entry) -> bool {
        entry.kind == Kind::Folder
            && (self.folder.source.as_ref() as &dyn std::any::Any)
                .is::<itinavis_files::LocalFiles>()
            && entry
                .path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("app"))
    }

    fn extra_file_actions(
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
        let single = self.on_parent()
            || (self.has_single_selection()
                && (self.marked.is_empty() || self.marked.contains(&**path)));
        for key in [
            "properties.title",
            "files.reveal_finder",
            "settings.context_menu.open",
        ] {
            let item = if key == "properties.title" {
                crate::shortcut::file_menu_item(key, "Alt+Enter").disabled(!single)
            } else {
                crate::shortcut::file_menu_item(key, "")
            };
            let owner = cx.weak_entity();
            let target = path.clone();
            let marks = marks.clone();
            menu = menu.item(item.on_click(move |_, win, cx| {
                let _ = owner.update(cx, |pane, cx| {
                    if !pane.ready()
                        || pane.folder.source.is_remote()
                        || !pane.folder.source.local_staging()
                        || pane.cursor_path() != Some(&target)
                        || pane.marked != *marks
                    {
                        return;
                    }
                    match key {
                        "properties.title" => {
                            if pane.on_parent() && !pane.current_folder_marked() {
                                pane.mark_current_folder(cx);
                            }
                            cx.emit(PaneEvent::Properties);
                        }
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
                            pane.macos_file_menu(Some(&target), win, cx);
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
    use super::{PaneOptions, PathBuf, file_urls};

    #[test]
    fn native_menu_is_opt_in_and_preserves_every_url() {
        let options: PaneOptions = serde_json::from_str("{}").unwrap();
        assert!(!options.system_context_menu);
        let options: PaneOptions = serde_json::from_str(r#"{"system_context_menu":true}"#).unwrap();
        assert!(options.system_context_menu);
        assert!(file_urls(&[]).is_none());
        assert!(file_urls(&[PathBuf::from("/tmp/foo"), PathBuf::from("relative")]).is_none());
        let paths = [
            PathBuf::from("/tmp/a #1.txt"),
            PathBuf::from("/tmp/путь 50%.txt"),
        ];
        let urls = file_urls(&paths).unwrap();
        assert_eq!(
            urls.iter()
                .map(|url| url.to_file_path().unwrap())
                .collect::<Vec<_>>(),
            paths
        );
    }
}
