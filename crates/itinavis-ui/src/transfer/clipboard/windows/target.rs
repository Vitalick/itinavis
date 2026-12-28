//! GPUI's Windows target unconditionally advertises COPY, even on a return to
//! the source. Keep its file events, but report the pane's actual decision to OLE.
use super::{
    DropFiles,
    drag::{enable_shell_caption, file_format, registered_format, set_data},
};
use crate::Workspace;
use gpui_kit::{
    AsyncWindowContext, Context, ExternalPaths, FileDropEvent, PlatformInput, WeakEntity, Window,
    component::WindowExt, point, px,
};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::{ExternalHover, FileDropAction};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    rc::Rc,
};
use windows::Win32::{
    Foundation::{E_POINTER, HWND, POINT, POINTL},
    Graphics::Gdi::ScreenToClient,
    System::{
        Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject, TYMED_HGLOBAL},
        Ole::{
            DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
            RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
        },
        SystemServices::MODIFIERKEYS_FLAGS,
    },
    UI::Shell::{
        CFSTR_DROPDESCRIPTION, CFSTR_PERFORMEDDROPEFFECT, CLSID_DragDropHelper, DROPDESCRIPTION,
        DROPIMAGE_COPY, DROPIMAGE_INVALID, DROPIMAGE_NONE, DragQueryFileW, HDROP,
        IDropTargetHelper,
    },
};
use windows::Win32::{
    System::{
        Ole::{DROPEFFECT_LINK, DROPEFFECT_MOVE, MK_ALT},
        SystemServices::{MK_CONTROL, MK_SHIFT},
    },
    UI::Shell::{DROPIMAGE_LINK, DROPIMAGE_MOVE},
};
use windows_core::{Ref, Result, implement};

pub(super) fn install(win: &Window, cx: &Context<Workspace>) -> Result<Option<HWND>> {
    let Ok(handle) = HasWindowHandle::window_handle(win) else {
        return Ok(None);
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Ok(None);
    };
    let hwnd = HWND(handle.hwnd.get() as _);
    let target: IDropTarget = FileTarget::new(hwnd, win.to_async(cx), cx.weak_entity()).into();
    // SAFETY: GPUI has registered this HWND on the current STA. OLE
    // retains the replacement until GPUI revokes it on window teardown.
    unsafe {
        RevokeDragDrop(hwnd)?;
        RegisterDragDrop(hwnd, &target)?;
    }
    Ok(Some(hwnd))
}

#[implement(IDropTarget)]
struct FileTarget {
    hwnd: HWND,
    window: AsyncWindowContext,
    owner: WeakEntity<Workspace>,
    helper: Option<IDropTargetHelper>,
    data: RefCell<Option<Rc<DragData>>>,
    feedback: Cell<Option<DROPEFFECT>>,
}

struct DragData {
    object: IDataObject,
    paths: ExternalPaths,
    allowed: DROPEFFECT,
    last_point: Cell<Option<POINT>>,
}

#[derive(PartialEq)]
enum Phase {
    Enter,
    Over,
    Drop,
}

fn effect_for(action: FileDropAction) -> DROPEFFECT {
    match action {
        FileDropAction::Copy => DROPEFFECT_COPY,
        FileDropAction::Move => DROPEFFECT_MOVE,
        FileDropAction::Link => DROPEFFECT_LINK,
    }
}

fn drop_action(
    paths: &[PathBuf],
    target: &Location,
    keys: MODIFIERKEYS_FLAGS,
    mask: DROPEFFECT,
) -> Option<FileDropAction> {
    let local = (target.source.as_ref() as &dyn std::any::Any).is::<LocalFiles>();
    let same_folder = local
        && paths.iter().any(|p| {
            p.parent()
                .is_some_and(|parent| itinavis_files::same_local_path(parent, &target.path))
        });
    let same_drive = local
        && paths
            .iter()
            .all(|p| p.components().next() == target.path.components().next());
    let default = if same_drive && !same_folder && mask.contains(DROPEFFECT_MOVE) {
        FileDropAction::Move
    } else {
        FileDropAction::Copy
    };
    let action = FileDropAction::requested(
        gpui_kit::Modifiers {
            control: keys.contains(MK_CONTROL),
            shift: keys.contains(MK_SHIFT),
            alt: keys.contains(MODIFIERKEYS_FLAGS(MK_ALT)),
            ..Default::default()
        },
        false,
        default,
    );
    if !mask.contains(effect_for(action))
        || (action == FileDropAction::Link && !local)
        || (action == FileDropAction::Move && same_folder)
        || (local && paths.iter().any(|p| target.path.starts_with(p)))
    {
        return None;
    }
    Some(action)
}

#[test]
fn file_drag_requires_the_requested_effect_and_checks_every_drive() {
    use FileDropAction::{Copy, Link, Move};
    let dest = Location {
        source: std::sync::Arc::new(LocalFiles),
        path: r"C:\dest".into(),
    };
    let files = [PathBuf::from(r"C:\src\file"), PathBuf::from(r"D:\other")];
    let same = &files[..1];
    let all = super::drag::allowed_effects();
    let plain = MODIFIERKEYS_FLAGS(0);
    assert_eq!(drop_action(same, &dest, plain, all), Some(Move));
    assert_eq!(drop_action(&files, &dest, plain, all), Some(Copy));
    assert_eq!(drop_action(same, &dest, plain, DROPEFFECT_COPY), Some(Copy));
    assert_eq!(drop_action(same, &dest, MK_SHIFT, DROPEFFECT_COPY), None);
    assert_eq!(drop_action(same, &dest, MK_CONTROL, DROPEFFECT_MOVE), None);
    assert_eq!(
        drop_action(&files, &dest, MK_SHIFT, DROPEFFECT_MOVE),
        Some(Move)
    );
    assert_eq!(
        drop_action(same, &dest, MK_SHIFT | MK_CONTROL, DROPEFFECT_LINK),
        Some(Link)
    );
    assert_eq!(
        drop_action(same, &dest, MODIFIERKEYS_FLAGS(MK_ALT), DROPEFFECT_COPY),
        None
    );
}

// CF_HDROP was extracted synchronously. A later review may be cancelled,
// and only Itinavis will perform a confirmed move. Never ask the source
// to delete anything, via either DoDragDrop or Performed DropEffect.
fn performed_effect(data: &IDataObject, requested: DROPEFFECT) -> DROPEFFECT {
    if requested != DROPEFFECT_MOVE {
        return requested;
    }
    if let Some(format) = registered_format(CFSTR_PERFORMEDDROPEFFECT)
        && let Ok(storage) = DropFiles::from_bytes(&DROPEFFECT_NONE.0.to_ne_bytes())
    {
        let _ = set_data(data, &format, storage);
    }
    DROPEFFECT_NONE
}

fn read_paths(data: &IDataObject) -> Option<ExternalPaths> {
    // SAFETY: query only CF_HDROP and release the medium exactly once after
    // copying the UTF-16 paths, including on malformed or empty data.
    unsafe {
        let mut storage = data.GetData(&file_format()).ok()?;
        let paths = (|| {
            if storage.tymed != TYMED_HGLOBAL.0 as u32 || storage.u.hGlobal.is_invalid() {
                return None;
            }
            let drop = HDROP(storage.u.hGlobal.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            if count == 0 {
                return None;
            }
            let mut paths = ExternalPaths(Default::default());
            for i in 0..count {
                let len = DragQueryFileW(drop, i, None);
                if len == 0 || len > 32767 {
                    return None;
                }
                let mut buf = vec![0; len as usize + 1];
                if DragQueryFileW(drop, i, Some(&mut buf)) != len {
                    return None;
                }
                let path = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
                if !path.is_absolute() || path.parent().is_none() {
                    return None;
                }
                paths.0.push(path);
            }
            Some(paths)
        })();
        ReleaseStgMedium(&mut storage);
        paths
    }
}

// Supply one description to the Shell helper. Windows renders its own icon.
// Clear our description when leaving so Explorer can show its next action.
fn describe(data: &IDataObject, effect: Option<DROPEFFECT>) {
    let mut message = [0; 260];
    let (image, title) = match effect {
        Some(DROPEFFECT_COPY) => (DROPIMAGE_COPY, Some("transfer.copy.title")),
        Some(DROPEFFECT_MOVE) => (DROPIMAGE_MOVE, Some("common.move")),
        Some(DROPEFFECT_LINK) => (DROPIMAGE_LINK, Some("transfer.link")),
        Some(_) => (DROPIMAGE_NONE, None),
        None => (DROPIMAGE_INVALID, None),
    };
    if let Some(title) = title {
        for (dst, ch) in message[..259]
            .iter_mut()
            .zip(itinavis::label(title).encode_utf16())
        {
            *dst = ch;
        }
    }
    let description = DROPDESCRIPTION {
        r#type: image,
        szMessage: message,
        ..Default::default()
    };
    let Some(format) = registered_format(CFSTR_DROPDESCRIPTION) else {
        return;
    };
    // SAFETY: DROPDESCRIPTION is packed. Copy its initialized bytes without
    // assuming u16 alignment, then transfer ownership to the data object.
    let bytes = unsafe {
        std::slice::from_raw_parts(
            std::ptr::from_ref(&description).cast::<u8>(),
            size_of::<DROPDESCRIPTION>(),
        )
    };
    if let Ok(storage) = DropFiles::from_bytes(bytes) {
        let _ = set_data(data, &format, storage);
    }
}

impl FileTarget {
    fn new(hwnd: HWND, window: AsyncWindowContext, owner: WeakEntity<Workspace>) -> Self {
        // Initialize on the UI thread before the first gesture, even if the
        // first file dragged on this machine comes from this window.
        // SAFETY: GPUI has initialized OLE on the window's STA.
        let helper = if hwnd.is_invalid() {
            None
        } else {
            unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() }
        };
        Self {
            hwnd,
            window,
            owner,
            helper,
            data: RefCell::default(),
            feedback: Cell::default(),
        }
    }

    fn dispatch(
        &self,
        mut pt: POINT,
        data: &DragData,
        phase: Phase,
        keys: MODIFIERKEYS_FLAGS,
        mask: DROPEFFECT,
    ) -> DROPEFFECT {
        // SAFETY: OLE supplies screen coordinates for this live target HWND.
        if !self.hwnd.is_invalid() && !unsafe { ScreenToClient(self.hwnd, &mut pt) }.as_bool() {
            return DROPEFFECT_NONE;
        }
        self.window
            .clone()
            .update(|win, cx| {
                let scale = win.scale_factor();
                let position = point(px(pt.x as f32 / scale), px(pt.y as f32 / scale));
                // OLE may deliver the final point only on Drop. A stationary
                // cursor must never retarget a tab that closed underneath it.
                if data.last_point.replace(Some(pt)) != Some(pt) {
                    if cx.has_global::<ExternalHover>() {
                        cx.remove_global::<ExternalHover>();
                    }
                    let event = match phase {
                        Phase::Enter => FileDropEvent::Entered {
                            position,
                            paths: data.paths.clone(),
                        },
                        _ => FileDropEvent::Pending { position },
                    };
                    win.dispatch_event(PlatformInput::FileDrop(event), cx);
                }
                let action = self.owner.upgrade().and_then(|owner| {
                    if win.has_active_dialog(cx) {
                        return None;
                    }
                    let (_, target) = ExternalHover::destination(cx)?;
                    let action =
                        drop_action(data.paths.paths(), &target, keys, mask & data.allowed)?;
                    owner
                        .read(cx)
                        .accepts_native_hover(owner.entity_id(), action, cx)
                        .then_some(action)
                });
                // Retain the target identity even for a rejected modifier.
                // The user may release that key without moving the pointer.
                if ExternalHover::action(cx) != action {
                    ExternalHover::set_action(action, cx);
                    win.refresh();
                }
                if phase == Phase::Drop {
                    let event = if action.is_some() {
                        FileDropEvent::Submit { position }
                    } else {
                        FileDropEvent::Exited
                    };
                    win.dispatch_event(PlatformInput::FileDrop(event), cx);
                }
                action.map_or(DROPEFFECT_NONE, effect_for)
            })
            .unwrap_or(DROPEFFECT_NONE)
    }

    fn update_feedback(&self, data: &IDataObject, effect: DROPEFFECT) {
        if self.feedback.replace(Some(effect)) != Some(effect) {
            describe(data, Some(effect));
        }
    }
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn test_shell_drop(
        window: AsyncWindowContext,
        owner: WeakEntity<Self>,
        point: POINTL,
        file: &std::path::Path,
        expected: DROPEFFECT,
        from_workspace: bool,
        release: MODIFIERKEYS_FLAGS,
    ) {
        use windows::Win32::System::{
            Ole::{MK_ALT, OleInitialize, OleUninitialize},
            SystemServices::{MK_CONTROL, MK_LBUTTON, MK_SHIFT},
        };
        // The GPUI test window uses client coordinates and has no HWND.
        // Run all COM callbacks, disabling only the native drag image.
        let receiver = FileTarget::new(HWND::default(), window, owner);
        let target: IDropTarget = receiver.into();
        let paths = gpui_kit::FileDragPaths::new([(file.to_owned(), file.is_dir())]);
        let accepted = expected != DROPEFFECT_NONE;
        // SAFETY: this test owns both COM objects on the same thread.
        unsafe {
            OleInitialize(None).unwrap();
            let data = super::drag::shell_data(&paths).unwrap();
            let initial_caption = super::drag::caption_flag(&data);
            let allowed = super::drag::allowed_effects();
            for cancel in [true, false] {
                let mut effect = allowed;
                target
                    .DragEnter(&data, MK_LBUTTON, point, &mut effect)
                    .unwrap();
                assert_eq!(effect, expected, "enter {file:?}");
                assert_description(
                    &data,
                    if expected == DROPEFFECT_MOVE {
                        DROPIMAGE_MOVE
                    } else if accepted {
                        DROPIMAGE_COPY
                    } else {
                        DROPIMAGE_NONE
                    },
                );
                for keys in [
                    MK_LBUTTON,
                    MK_LBUTTON | MK_CONTROL,
                    MK_LBUTTON | MK_SHIFT,
                    MK_LBUTTON | MODIFIERKEYS_FLAGS(MK_ALT),
                    MK_LBUTTON | MK_CONTROL | MK_SHIFT,
                ] {
                    effect = allowed;
                    target.DragOver(keys, point, &mut effect).unwrap();
                    let hover = if accepted {
                        if keys.contains(MODIFIERKEYS_FLAGS(MK_ALT))
                            || keys.contains(MK_CONTROL | MK_SHIFT)
                        {
                            DROPEFFECT_LINK
                        } else if keys.contains(MK_CONTROL) {
                            DROPEFFECT_COPY
                        } else if keys.contains(MK_SHIFT) && expected == DROPEFFECT_COPY {
                            // Explorer dropped the item into its own parent.
                            DROPEFFECT_NONE
                        } else {
                            expected
                        }
                    } else {
                        expected
                    };
                    assert_eq!(effect, hover, "hover {keys:?}");
                    if hover == DROPEFFECT_LINK {
                        assert_description(&data, DROPIMAGE_LINK);
                    }
                }
                if cancel {
                    target.DragLeave().unwrap();
                    assert_description(&data, DROPIMAGE_INVALID);
                    assert_eq!(
                        super::drag::caption_flag(&data),
                        if from_workspace {
                            Some(1)
                        } else {
                            initial_caption
                        }
                    );
                } else {
                    if accepted && release == MODIFIERKEYS_FLAGS(0) {
                        // Final pointer motion may arrive with Drop itself.
                        effect = allowed;
                        target
                            .DragOver(MK_LBUTTON, POINTL { x: -10, y: -10 }, &mut effect)
                            .unwrap();
                        assert_eq!(effect, DROPEFFECT_NONE);
                    }
                    effect = allowed;
                    target.Drop(&data, release, point, &mut effect).unwrap();
                    let final_effect = if release.contains(MK_CONTROL | MK_SHIFT)
                        || release.contains(MODIFIERKEYS_FLAGS(MK_ALT))
                    {
                        DROPEFFECT_LINK
                    } else if release.contains(MK_CONTROL) {
                        DROPEFFECT_COPY
                    } else {
                        expected
                    };
                    if final_effect == DROPEFFECT_MOVE {
                        assert_eq!(effect, DROPEFFECT_NONE, "source must not delete");
                        assert_eq!(
                            super::drag::data_flag(&data, CFSTR_PERFORMEDDROPEFFECT),
                            Some(0)
                        );
                    } else {
                        assert_eq!(effect, final_effect, "drop");
                    }
                }
            }
            drop(data);
            drop(target);
            OleUninitialize();
        }
    }
}

#[cfg(test)]
fn assert_description(data: &IDataObject, expected: windows::Win32::UI::Shell::DROPIMAGETYPE) {
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    // SAFETY: this test is reading its own DROPDESCRIPTION from the STA.
    unsafe {
        let mut storage = data
            .GetData(&registered_format(CFSTR_DROPDESCRIPTION).unwrap())
            .unwrap();
        let mem = storage.u.hGlobal.0;
        let src = GlobalLock(mem).cast::<DROPDESCRIPTION>();
        assert!(!src.is_null());
        let description = src.read_unaligned();
        GlobalUnlock(mem);
        ReleaseStgMedium(&mut storage);
        let image = description.r#type;
        let text = description.szMessage;
        assert_eq!(image, expected);
        assert_eq!(
            text[0] != 0,
            matches!(expected, DROPIMAGE_COPY | DROPIMAGE_MOVE | DROPIMAGE_LINK)
        );
    }
}

fn screen(pt: &POINTL) -> POINT {
    POINT { x: pt.x, y: pt.y }
}

impl IDropTarget_Impl for FileTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE supplies a writable effect for the duration of this call.
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let data = data.ok()?;
        let paths = (*effect & super::drag::allowed_effects() != DROPEFFECT_NONE)
            .then(|| read_paths(data))
            .flatten();
        let mask = *effect;
        *effect = DROPEFFECT_NONE;
        if let Some(paths) = paths {
            let drag = Rc::new(DragData {
                object: data.clone(),
                paths,
                allowed: mask,
                last_point: Cell::default(),
            });
            self.data.replace(Some(drag.clone()));
            *effect = self.dispatch(screen(pt), &drag, Phase::Enter, keys, mask);
            self.update_feedback(data, *effect);
        }
        if let Some(helper) = &self.helper {
            // SAFETY: the data and screen point live until the call returns.
            unsafe {
                let _ = helper.DragEnter(self.hwnd, data, &screen(pt), *effect);
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: the in/out effect belongs to this OLE callback.
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let data = self.data.borrow().clone();
        *effect = if let Some(data) = data {
            let allowed = self.dispatch(screen(pt), &data, Phase::Over, keys, *effect);
            self.update_feedback(&data.object, allowed);
            allowed
        } else {
            DROPEFFECT_NONE
        };
        if let Some(helper) = &self.helper {
            // SAFETY: the screen point lives until the call returns.
            unsafe {
                let _ = helper.DragOver(&screen(pt), *effect);
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        let data = self.data.take();
        self.feedback.set(None);
        if let Some(helper) = &self.helper {
            // SAFETY: balance the helper's DragEnter on the same STA.
            unsafe {
                let _ = helper.DragLeave();
            }
        }
        if let Some(data) = data {
            describe(&data.object, None);
            let outgoing = self.window.clone().update(|win, cx| {
                win.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Exited), cx);
                Workspace::workspaces(cx).any(|w| w.read(cx).drag_origin.is_some())
            });
            // DragLeave clears IsShowingText on the shared data object.
            // A drag from Itinavis may pass through another workspace.
            if matches!(outgoing, Ok(true)) {
                enable_shell_caption(&data.object);
            }
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: the in/out effect belongs to this OLE callback.
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let data = data.ok()?;
        let Some(drag) = self.data.take() else {
            *effect = DROPEFFECT_NONE;
            return self.DragLeave();
        };
        self.feedback.set(None);
        let requested = self.dispatch(screen(pt), &drag, Phase::Drop, keys, *effect);
        *effect = performed_effect(data, requested);
        if let Some(helper) = &self.helper {
            // SAFETY: the data and screen point live until the call returns.
            unsafe {
                let _ = helper.Drop(data, &screen(pt), *effect);
            }
        }
        Ok(())
    }
}
