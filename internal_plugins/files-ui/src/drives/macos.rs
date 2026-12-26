use super::*;
use crate::context::macos::native::{self, Action, Target};
use gpui_kit::component::WindowExt;
use objc2::MainThreadMarker;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSEvent;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSNumber, NSURL, NSURLVolumeIsEjectableKey};

pub(super) fn ejectable(drive: &Drive) -> bool {
    if drive.root.parent().is_none() || FilePane::disk_id(drive.device.as_deref()).is_none() {
        return false;
    }
    autoreleasepool(|_| {
        let url = NSURL::from_directory_path(&drive.root)?;
        let mut value = None;
        // SAFETY: this resource key returns an optional NSNumber. Check the
        // object's class before reading it and keep it inside the pool.
        unsafe {
            url.getResourceValue_forKey_error(&mut value, NSURLVolumeIsEjectableKey)
                .ok()?;
        }
        Some(value?.downcast::<NSNumber>().ok()?.boolValue())
    })
    .unwrap_or(false)
}

fn busy(domain: &str, code: isize) -> bool {
    match domain {
        "NSOSStatusErrorDomain" => code == -47, // fBsyErr
        "NSPOSIXErrorDomain" => i32::try_from(code).is_ok_and(|n| {
            std::io::Error::from_raw_os_error(n).kind() == std::io::ErrorKind::ResourceBusy
        }),
        _ => false,
    }
}

pub(super) fn eject(drive: &Drive) -> Result<(), String> {
    if !ejectable(drive) {
        return Err(label("drives.disconnected"));
    }
    autoreleasepool(|_| {
        let url =
            NSURL::from_directory_path(&drive.root).ok_or_else(|| label("drives.disconnected"))?;
        NSWorkspace::sharedWorkspace()
            .unmountAndEjectDeviceAtURL_error(&url)
            .map_err(|error| {
                if busy(&error.domain().to_string(), error.code()) {
                    label("drives.eject_busy")
                } else {
                    format!(
                        "{} · {}",
                        label("drives.eject_failed"),
                        error.localizedDescription()
                    )
                }
            })
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum VolumeAction {
    Open,
    NewTab,
    OpenFinder,
    CopyPath,
    Info,
    Eject,
    SystemMenu,
}

fn volume_actions(drive: &Drive, removable: bool) -> Vec<VolumeAction> {
    use VolumeAction::*;
    let mut actions = vec![Open, NewTab, OpenFinder, CopyPath, Info];
    if removable && drive.root.parent().is_some() {
        actions.push(Eject);
    }
    actions.push(SystemMenu);
    actions
}

fn volume_info(drive: &Drive, win: &mut Window, cx: &mut App) {
    let mut lines = vec![(label("properties.path"), drive.root.display().to_string())];
    if let Some(device) = &drive.device {
        lines.push((label("drives.format.id"), device.display().to_string()));
    }
    if let Some(space) = drive.space {
        lines.extend([
            (label("drives.capacity"), format_size(space.total, false)),
            (
                label("drives.used"),
                format_size(space.total.saturating_sub(space.available), false),
            ),
            (label("drives.free"), format_size(space.available, false)),
        ]);
    } else {
        lines.push((label("drives.capacity"), label("drives.unavailable")));
    }
    let details = lines
        .iter()
        .map(|(key, value)| format!("{key} {value}"))
        .collect::<Vec<_>>()
        .join(", ");
    win.open_dialog(cx, move |dialog, _, _| {
        dialog.title(label("properties.title")).child(
            div()
                .id("volume-properties")
                .role(Role::Status)
                .aria_label(details.clone())
                .flex()
                .flex_col()
                .gap_2()
                .children(lines.iter().map(|(key, value)| {
                    div()
                        .flex()
                        .gap_3()
                        .child(div().w_32().flex_none().child(key.clone()))
                        .child(div().min_w_0().child(value.clone()))
                })),
        )
    });
}

impl FilePane {
    fn macos_drive_menu(&self, drive: Drive, win: &mut Window, cx: &mut Context<Self>) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let at = NSEvent::mouseLocation();
        let picker = self.drives.picker_id();
        let check = drive.clone();
        let job = cx.background_spawn(async move { ejectable(&check) });
        cx.spawn_in(win, async move |owner, cx| {
            let removable = job.await;
            let current = |pane: &FilePane| {
                pane.drives.picker_id() == picker
                    && pane
                        .drives
                        .items
                        .iter()
                        .any(|d| catalog::same_mount(d, &drive))
            };
            if !owner
                .update_in(cx, |pane, win, _| win.is_window_active() && current(pane))
                .unwrap_or(false)
            {
                return;
            }
            // Escape dismisses only the native popup and leaves the picker in place.
            let Some(action) = native::choose(
                mtm,
                at,
                std::slice::from_ref(&drive.root),
                Target::Volume { removable },
            ) else {
                return;
            };
            let _ = owner.update(cx, |pane, cx| {
                if !current(pane) {
                    return;
                }
                pane.close_drive_picker(picker, cx);
                if action == Action::Eject {
                    pane.remove_volume(drive.clone(), eject, cx);
                } else {
                    pane.run_mac_action(action, vec![drive.root.clone()], cx);
                }
            });
        })
        .detach();
    }
}

fn volume_name(root: &Path) -> Option<String> {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSString, NSURL, NSURLVolumeLocalizedNameKey};

    autoreleasepool(|_| {
        let url = NSURL::from_directory_path(root)?;
        let mut value = None;
        // SAFETY: Foundation writes an optional object for this read-only
        // resource key. Check that it is an NSString before reading it.
        unsafe {
            url.getResourceValue_forKey_error(&mut value, NSURLVolumeLocalizedNameKey)
                .ok()?;
        }
        Some(value?.downcast::<NSString>().ok()?.to_string())
    })
}

impl DriveDesktop for FilePane {
    const PLACES_WIDTH: f32 = 15.;

    // The startup volume also has a BSD identifier despite being mounted at "/".
    fn disk_id(device: Option<&Path>) -> Option<&str> {
        let id = device?.file_name()?.to_str()?;
        id.starts_with("disk").then_some(id)
    }

    fn probe_volume(drive: &mut Drive) -> computer::Volume {
        if Self::disk_id(drive.device.as_deref()).is_some()
            && let Some(name) = volume_name(&drive.root)
        {
            drive.label = name;
        }
        computer::Volume {
            ejectable: ejectable(drive),
            ..Default::default()
        }
    }

    fn eject_volume(drive: &Drive) -> Result<(), String> {
        eject(drive)
    }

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
        let picker = self.drives.picker_id();
        self.drives.desktop = None;
        if self.options.system_context_menu {
            self.macos_drive_menu(drive, win, cx);
            return;
        }
        let at = win.mouse_position();
        let check = drive.clone();
        let job = cx.background_spawn(async move { ejectable(&check) });
        cx.spawn_in(win, async move |owner, cx| {
            let removable = job.await;
            let _ = owner.update_in(cx, |pane, win, cx| {
                if !win.is_window_active()
                    || pane.options.system_context_menu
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
                        use VolumeAction::*;
                        for action in volume_actions(&drive, removable) {
                            let title = match action {
                                Open => label("common.open"),
                                NewTab => label("drives.new_tab"),
                                OpenFinder => label("files.open_finder"),
                                CopyPath => label("properties.copy_path"),
                                Info => label("properties.title"),
                                Eject => label("drives.eject_named").replace(
                                    "{name}",
                                    &drive.root.file_name().unwrap_or_default().to_string_lossy(),
                                ),
                                SystemMenu => label("settings.context_menu.open"),
                            };
                            if matches!(action, Info | SystemMenu) {
                                menu = menu.separator();
                            }
                            let owner = owner.clone();
                            let drive = drive.clone();
                            menu =
                                menu.item(PopupMenuItem::new(title).on_click(move |_, win, cx| {
                                    let _ = owner.update(cx, |pane, cx| {
                                        if pane.drives.picker_id() != picker
                                            || !pane
                                                .drives
                                                .items
                                                .iter()
                                                .any(|d| catalog::same_mount(d, &drive))
                                        {
                                            return;
                                        }
                                        pane.close_drive_picker(picker, cx);
                                        match action {
                                            Open => pane.switch_drive(&drive.root, cx),
                                            NewTab => {
                                                cx.emit(PaneEvent::OpenLocalTab(drive.root.clone()))
                                            }
                                            OpenFinder => cx.open_with_system(&drive.root),
                                            CopyPath => {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    drive.root.to_string_lossy().into_owned(),
                                                ))
                                            }
                                            Info => {
                                                // Closing a picker queues FocusList. Let it run before
                                                // the dialog claims keyboard focus for Escape.
                                                let drive = drive.clone();
                                                win.defer(cx, move |win, cx| {
                                                    volume_info(&drive, win, cx)
                                                });
                                            }
                                            Eject => pane.remove_volume(drive.clone(), eject, cx),
                                            SystemMenu => {
                                                pane.macos_drive_menu(drive.clone(), win, cx)
                                            }
                                        }
                                    });
                                }));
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

#[cfg(test)]
mod tests {
    use super::{Drive, DriveKind, VolumeAction, busy, volume_actions, volume_name};
    use std::path::Path;

    #[test]
    fn startup_volume_has_a_display_name_even_without_a_mount_basename() {
        assert!(volume_name(Path::new("/")).is_some_and(|name| !name.is_empty()));
    }

    #[test]
    fn volume_commands_depend_on_the_actual_mount() {
        use VolumeAction::*;
        let root = Drive::new("/", DriveKind::Local);
        let external = Drive::new("/Volumes/SD", DriveKind::Removable);
        assert_eq!(
            volume_actions(&root, true),
            [Open, NewTab, OpenFinder, CopyPath, Info, SystemMenu]
        );
        assert_eq!(
            volume_actions(&external, false),
            [Open, NewTab, OpenFinder, CopyPath, Info, SystemMenu]
        );
        assert_eq!(
            volume_actions(&external, true),
            [Open, NewTab, OpenFinder, CopyPath, Info, Eject, SystemMenu]
        );
    }

    #[test]
    fn busy_ejection_codes_are_specific_to_their_error_domain() {
        assert!(busy("NSOSStatusErrorDomain", -47));
        assert!(busy("NSPOSIXErrorDomain", 16)); // EBUSY
        assert!(!busy("NSOSStatusErrorDomain", 16));
        assert!(!busy("NSCocoaErrorDomain", -47));
        assert!(!busy("NSPOSIXErrorDomain", 13));
    }
}
