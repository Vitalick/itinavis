//! AppKit tracks the menu in a nested event loop. Keep the Objective-C
//! target local and return the user's choice before touching the GPUI pane.
use itinavis::label;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, sel,
};
use objc2_app_kit::{NSImage, NSMenu, NSMenuItem, NSSharingServicePicker, NSWorkspace};
use objc2_foundation::{NSFileManager, NSObject, NSPoint, NSSize, NSString, NSURL};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
};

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

#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    Open,
    OpenWith(PathBuf),
    Reveal,
    Info,
    Rename,
    Duplicate,
    QuickLook,
    Copy,
    CopyPath,
    Trash,
    Eject,
    Share,
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Files { writable: bool },
    Volume { removable: bool },
}

fn actions(target: Target, count: usize) -> Vec<Action> {
    use Action::*;
    let mut items = vec![Open, Reveal];
    match target {
        Target::Files { writable } => {
            if writable {
                items.push(Trash);
            }
            items.push(Info);
            if writable {
                if count == 1 {
                    items.push(Rename);
                }
                items.push(Duplicate);
            }
            items.extend([QuickLook, Copy, CopyPath, Share]);
        }
        Target::Volume { removable } => {
            if removable {
                items.push(Eject);
            }
            items.extend([Info, CopyPath]);
        }
    }
    items
}

impl Action {
    fn title_icon(&self, path: &Path) -> (String, &'static str) {
        use Action::*;
        let (key, icon) = match self {
            Open => ("common.open", "arrow.up.forward.square"),
            Reveal => ("files.reveal_finder", "folder"),
            Info => ("settings.context_menu.get_info", "info.circle"),
            Rename => ("common.rename", "pencil"),
            Duplicate => ("settings.context_menu.duplicate", "plus.square.on.square"),
            QuickLook => ("settings.context_menu.quick_look", "eye"),
            Copy => ("common.copy", "doc.on.doc"),
            CopyPath => ("properties.copy_path", "link"),
            Trash => ("settings.context_menu.trash", "trash"),
            Eject => {
                return (
                    label("drives.eject_named").replace(
                        "{name}",
                        &path.file_name().unwrap_or_default().to_string_lossy(),
                    ),
                    "eject",
                );
            }
            Share => ("settings.context_menu.share", "square.and.arrow.up"),
            OpenWith(app) => {
                let name = NSFileManager::defaultManager()
                    .displayNameAtPath(&NSString::from_str(&app.to_string_lossy()))
                    .to_string();
                return (name.trim_end_matches(".app").to_string(), "");
            }
        };
        (label(key), icon)
    }
}

fn add(
    menu: &NSMenu,
    target: &ItinavisFileMenuTarget,
    actions: &mut Vec<Action>,
    action: Action,
    path: &Path,
) {
    let (title, symbol) = action.title_icon(path);
    // SAFETY: this selector is implemented above. The target outlives both menus.
    let item = unsafe {
        let item = menu.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(&title),
            Some(sel!(chooseFileAction:)),
            &NSString::new(),
        );
        item.setTarget(Some(target));
        item
    };
    item.setTag(actions.len() as isize);
    let image = if let Action::OpenWith(app) = &action {
        let icon =
            NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&app.to_string_lossy()));
        icon.setSize(NSSize::new(16., 16.));
        Some(icon)
    } else {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            None,
        )
    };
    item.setImage(image.as_deref());
    actions.push(action);
}

fn applications(path: &Path) -> Vec<PathBuf> {
    let Some(url) = NSURL::from_file_path(path) else {
        return Vec::new();
    };
    let ws = NSWorkspace::sharedWorkspace();
    let default = ws
        .URLForApplicationToOpenURL(&url)
        .and_then(|u| u.to_file_path());
    let mut apps: Vec<_> = ws
        .URLsForApplicationsToOpenURL(&url)
        .iter()
        .filter_map(|u| u.to_file_path())
        .collect();
    apps.sort_by_cached_key(|app| {
        (
            Some(app) != default.as_ref(),
            app.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase(),
            app.clone(),
        )
    });
    apps.dedup();
    apps
}

pub(crate) fn choose(
    mtm: MainThreadMarker,
    at: NSPoint,
    paths: &[PathBuf],
    kind: Target,
) -> Option<Action> {
    let path = paths.first()?;
    let target = ItinavisFileMenuTarget::alloc(mtm).set_ivars(Cell::new(None));
    // SAFETY: the target has initialized ivars and inherits NSObject's init.
    let target: Retained<ItinavisFileMenuTarget> = unsafe { msg_send![super(target), init] };
    let menu = NSMenu::new(mtm);
    let mut commands = Vec::new();
    let mut sharing = None;
    for action in actions(kind, paths.len()) {
        if matches!(
            action,
            Action::Info | Action::Copy | Action::Trash | Action::Eject
        ) {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        if action == Action::Share {
            let urls = super::file_urls(paths)?;
            // SAFETY: every element of this immutable NSArray is a shareable NSURL.
            let picker = unsafe {
                NSSharingServicePicker::initWithItems(
                    NSSharingServicePicker::alloc(),
                    urls.cast_unchecked(),
                )
            };
            let item = picker.standardShareMenuItem(mtm);
            item.setTitle(&NSString::from_str(&label("settings.context_menu.share")));
            menu.addItem(&item);
            sharing = Some(picker);
            continue;
        }
        let open = action == Action::Open;
        add(&menu, &target, &mut commands, action, path);
        if open && paths.len() == 1 && matches!(kind, Target::Files { .. }) && !path.is_dir() {
            let apps = applications(path);
            if !apps.is_empty() {
                let parent = NSMenuItem::new(mtm);
                parent.setTitle(&NSString::from_str(&label(
                    "settings.context_menu.open_with",
                )));
                let submenu = NSMenu::new(mtm);
                for app in apps {
                    add(
                        &submenu,
                        &target,
                        &mut commands,
                        Action::OpenWith(app),
                        path,
                    );
                }
                parent.setSubmenu(Some(&submenu));
                menu.addItem(&parent);
            }
        }
    }
    let chosen = menu.popUpMenuPositioningItem_atLocation_inView(None, at, None);
    if let Some(index) = target.ivars().get() {
        return commands.into_iter().nth(index);
    }
    // The standard Share item is handled directly by its picker.
    (chosen && sharing.is_some()).then_some(Action::Share)
}

pub(super) fn rename_destination(mtm: MainThreadMarker, path: &Path) -> Option<PathBuf> {
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSTextField};
    let old_name = path.file_name()?.to_str()?;
    let prompt = NSAlert::new(mtm);
    let title = NSString::from_str(&label("common.rename"));
    prompt.setMessageText(&title);
    prompt.addButtonWithTitle(&title);
    prompt
        .addButtonWithTitle(&NSString::from_str(&label("common.cancel")))
        .setKeyEquivalent(&NSString::from_str("\u{1b}"));
    let text = NSTextField::textFieldWithString(&NSString::from_str(old_name), mtm);
    text.setFrameSize(NSSize::new(340., 24.));
    prompt.setAccessoryView(Some(&text));
    prompt.window().setInitialFirstResponder(Some(&text));
    if prompt.runModal() != NSAlertFirstButtonReturn {
        return None;
    }
    let name = text.stringValue().to_string();
    if name == old_name {
        return None;
    }
    if !valid_name(&name) {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&label("files.name_invalid")));
        alert.runModal();
        return None;
    }
    Some(path.with_file_name(name))
}

fn valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\0'])
}

pub(super) fn rename(path: &Path, destination: &Path) -> Result<(), String> {
    objc2::rc::autoreleasepool(|_| {
        let src = NSURL::from_file_path(path).ok_or_else(super::failed)?;
        let dst = NSURL::from_file_path(destination).ok_or_else(super::failed)?;
        // NSFileManager rejects an existing destination instead of replacing it.
        NSFileManager::defaultManager()
            .moveItemAtURL_toURL_error(&src, &dst)
            .map_err(|e| e.localizedDescription().to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::{Action::*, Target, actions};

    #[test]
    fn native_rename_never_moves_to_another_folder_or_overwrites_a_file() {
        for name in ["", "..", ".", "a/b", "/tmp/test"] {
            assert!(!super::valid_name(name));
        }
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("old");
        let b = dir.path().join("new");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(super::rename(&a, &b).is_err());
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
        let c = dir.path().join("файл 50%.txt");
        super::rename(&a, &c).unwrap();
        assert_eq!(std::fs::read(&c).unwrap(), b"a");
    }

    #[test]
    fn native_commands_distinguish_selections_and_volumes() {
        let files = Target::Files { writable: true };
        let single = actions(files, 1);
        assert!(single.contains(&Rename) && single.contains(&QuickLook) && single.contains(&Share));
        let multi = actions(files, 2);
        assert!(!multi.contains(&Rename));
        assert!(multi.contains(&Copy) && multi.contains(&Trash) && multi.contains(&Duplicate));
        let read_only = actions(Target::Files { writable: false }, 1);
        assert!(
            !read_only.contains(&Trash)
                && !read_only.contains(&Duplicate)
                && !read_only.contains(&Rename)
        );
        assert_eq!(
            actions(Target::Volume { removable: false }, 1),
            [Open, Reveal, Info, CopyPath]
        );
        assert_eq!(
            actions(Target::Volume { removable: true }, 1),
            [Open, Reveal, Eject, Info, CopyPath]
        );
    }
}
