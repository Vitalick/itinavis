use super::*;
use crate::context::macos::{choose, show_in_finder};
use objc2::{MainThreadMarker, rc::autoreleasepool};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSNumber, NSURL, NSURLVolumeIsEjectableKey};

pub(super) fn ejectable(drive: &Drive) -> bool {
    if drive.root.parent().is_none() || mac_disk_id(drive.device.as_deref()).is_none() {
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

impl FilePane {
    pub(super) fn show_drive_context(
        &mut self,
        root: &Path,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(drive) = self.drives.items.iter().find(|d| d.root == root).cloned() else {
            return;
        };
        if self.drives.monitor.is_none() {
            return;
        }
        let picker = self.drives.picker_id();
        if picker.is_none() {
            cx.emit(PaneEvent::FocusList);
        }
        let check = drive.clone();
        let job = cx.background_spawn(async move {
            let shown = show_in_finder(vec![check.root.clone()]);
            (shown, !shown && ejectable(&check))
        });
        cx.spawn_in(win, async move |owner, cx| {
            let (shown, removable) = job.await;
            if shown
                || !owner
                    .update_in(cx, |pane, win, _| {
                        win.is_window_active()
                            && pane.drives.picker_id() == picker
                            && pane
                                .drives
                                .items
                                .iter()
                                .any(|d| catalog::same_mount(d, &drive))
                    })
                    .unwrap_or(false)
            {
                return;
            }
            let mut items = vec!["files.open_finder", "properties.copy_path"];
            if removable {
                items.push("drives.eject");
            }
            let Some(key) = choose(mtm, &items).and_then(|i| items.get(i).copied()) else {
                return;
            };
            let _ = owner.update(cx, |pane, cx| {
                if !pane
                    .drives
                    .items
                    .iter()
                    .any(|d| catalog::same_mount(d, &drive))
                {
                    return;
                }
                pane.close_drive_picker(picker, cx);
                match key {
                    "files.open_finder" => cx.open_with_system(&drive.root),
                    "properties.copy_path" => cx.write_to_clipboard(ClipboardItem::new_string(
                        drive.root.to_string_lossy().into_owned(),
                    )),
                    "drives.eject" => pane.remove_volume(drive, eject, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::busy;

    #[test]
    fn busy_ejection_codes_are_specific_to_their_error_domain() {
        assert!(busy("NSOSStatusErrorDomain", -47));
        assert!(busy("NSPOSIXErrorDomain", 16)); // EBUSY
        assert!(!busy("NSOSStatusErrorDomain", 16));
        assert!(!busy("NSCocoaErrorDomain", -47));
        assert!(!busy("NSPOSIXErrorDomain", 13));
    }
}
