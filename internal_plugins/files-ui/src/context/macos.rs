//! AppKit tracks the native popup on the main thread. Resolve the selection
//! again after the nested event loop before dispatching any pane command.
use super::*;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::{NSEvent, NSMenu, NSMenuItem, NSWorkspace};
use objc2_foundation::{NSArray, NSObject, NSString, NSURL};
use std::cell::Cell;

define_class!(
    // SAFETY: NSObject has no subclassing requirements. Only the main
    // thread creates and accesses this target and its selection.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<Option<usize>>]
    struct ItinavisFileMenuTarget;

    impl ItinavisFileMenuTarget {
        // SAFETY: this selector is only installed on our NSMenuItems.
        #[unsafe(method(chooseFileAction:))]
        fn choose(&self, sender: &NSMenuItem) {
            self.ivars().set(usize::try_from(sender.tag()).ok());
        }
    }
);

pub(crate) fn choose(mtm: MainThreadMarker, items: &[&str]) -> Option<usize> {
    let target = ItinavisFileMenuTarget::alloc(mtm).set_ivars(Cell::new(None));
    // SAFETY: the target has initialized ivars and inherits NSObject's init.
    let target: Retained<ItinavisFileMenuTarget> = unsafe { msg_send![super(target), init] };
    let menu = NSMenu::new(mtm);
    for (index, key) in items.iter().enumerate() {
        // SAFETY: the target implements the selector and outlives menu tracking.
        unsafe {
            let item = menu.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(&label(key)),
                Some(sel!(chooseFileAction:)),
                &NSString::new(),
            );
            item.setTag(index as isize);
            item.setTarget(Some(&target));
        }
    }
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
    target.ivars().get()
}

// Finder provides extension actions and Services for the actual selection.
// Arguments remain separate from the script, including paths with quotes.
pub(crate) fn show_in_finder(paths: Vec<PathBuf>) -> bool {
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
    pub(super) fn finder_menu(
        &self,
        path: Option<&Path>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let mut items = Vec::new();
        if path.is_some() {
            items.extend(["common.open", "files.reveal_finder"]);
            if PaneCommand::Copy.available() {
                items.push("common.copy");
            }
            items.extend(["properties.copy_path", "settings.context_menu.app"]);
        } else {
            items.extend(["files.open_finder", "properties.copy_path"]);
            if self.writable() && PaneCommand::Create.available() {
                items.push("files.mkdir");
            }
            if self.writable() && itinavis_plugins::enabled(itinavis_plugins::Plugin::Transfers) {
                items.push("files.paste");
            }
            items.push("common.refresh");
        }
        let folder = self.folder.path.clone();
        let selection = self
            .menu_paths(path)
            .into_iter()
            .map(Path::to_owned)
            .collect();
        let path = path.map(Path::to_owned);
        let marks = self.marked.clone();
        cx.spawn_in(win, async move |owner, cx| {
            if path.is_some() {
                if cx
                    .background_executor()
                    .spawn(async move { show_in_finder(selection) })
                    .await
                {
                    return;
                }
                // Permission may have been denied, or focus may have moved
                // while the system displayed a consent prompt.
                if !owner
                    .update_in(cx, |pane, win, cx| {
                        win.is_window_active()
                            && pane.use_system_menu()
                            && pane.folder.path == folder
                            && pane.marked == marks
                            && pane.current().map(|e| &e.path) == path.as_ref()
                    })
                    .unwrap_or(false)
                {
                    return;
                }
            }
            let Some(key) = choose(mtm, &items).and_then(|i| items.get(i).copied()) else {
                return;
            };
            let _ = owner.update_in(cx, |pane, win, cx| {
                if !pane.use_system_menu()
                    || pane.folder.path != folder
                    || pane.marked != marks
                    || path
                        .as_ref()
                        .is_some_and(|p| pane.current().is_none_or(|e| e.path != *p))
                {
                    return;
                }
                match key {
                    "common.open" => pane.open_external(cx),
                    "files.open_finder" => cx.open_with_system(&folder),
                    "files.reveal_finder" => {
                        let urls = pane
                            .menu_paths(path.as_deref())
                            .into_iter()
                            .filter_map(NSURL::from_file_path)
                            .collect::<Vec<_>>();
                        NSWorkspace::sharedWorkspace()
                            .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
                    }
                    "common.copy" => {
                        if let Some(path) = &path {
                            pane.copy_menu_files(path, cx);
                        }
                    }
                    "properties.copy_path" => {
                        let path = path.as_ref().unwrap_or(&folder);
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            path.to_string_lossy().into_owned(),
                        ));
                    }
                    "settings.context_menu.app" => pane.open_context(win, cx),
                    "files.mkdir" if pane.writable() => {
                        if pane.on_parent() {
                            pane.selected = None;
                        }
                        cx.emit(PaneEvent::Command(PaneCommand::Create));
                    }
                    "files.paste" if pane.writable() => cx.emit(PaneEvent::PasteFiles),
                    "common.refresh" => pane.reload(cx),
                    _ => {}
                }
            });
        })
        .detach();
        true
    }
}
