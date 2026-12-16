//! Explorer's context menu for real local shell items and folder backgrounds.
//! All COM objects and window procedures stay on the GPUI window thread.
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::Com::CoTaskMemFree,
        UI::{
            Shell::{self, Common::ITEMIDLIST, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCSTR},
};

struct Child(*mut ITEMIDLIST);
impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: ParseDisplayName transfers one task-allocated PIDL to us.
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: the popup was created here and never attached to a window.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub(super) struct Menu {
    hwnd: HWND,
    at: POINT,
    popup: Popup,
    handler: IContextMenu,
    _view: Option<IShellView>,
}

pub(super) fn prepare(dir: &Path, paths: &[&Path], win: &Window) -> Option<Menu> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(win).ok()?.as_raw() else {
        return None;
    };
    build(dir, paths, HWND(handle.hwnd.get() as _))
}

fn build(dir: &Path, paths: &[&Path], hwnd: HWND) -> Option<Menu> {
    // SAFETY: this is the live GPUI owner on its COM-initialized UI thread.
    // The UTF-16 paths and all relative identifiers outlive their respective calls.
    unsafe {
        let mut at = POINT::default();
        GetCursorPos(&mut at).ok()?;
        let root: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(dir.as_os_str()), None).ok()?;
        let folder: IShellFolder = root.BindToHandler(None, &BHID_SFObject).ok()?;
        let (handler, view): (IContextMenu, _) = if paths.is_empty() {
            let view: IShellView = folder.CreateViewObject(hwnd).ok()?;
            (view.GetItemObject(SVGIO_BACKGROUND).ok()?, Some(view))
        } else {
            let mut ids = Vec::with_capacity(paths.len());
            for path in paths {
                if path.parent()? != dir {
                    return None;
                }
                let mut id = Child(std::ptr::null_mut());
                folder
                    .ParseDisplayName(
                        hwnd,
                        None,
                        &HSTRING::from(path.file_name()?),
                        None,
                        &mut id.0,
                        &mut 0,
                    )
                    .ok()?;
                if id.0.is_null() {
                    return None;
                }
                ids.push(id);
            }
            let items = ids.iter().map(|id| id.0.cast_const()).collect::<Vec<_>>();
            (folder.GetUIObjectOf(hwnd, &items, None).ok()?, None)
        };
        let popup = Popup(CreatePopupMenu().ok()?);
        handler
            .QueryContextMenu(popup.0, 0, 1, 0x7fff, CMF_NORMAL)
            .ok()
            .ok()?;
        if GetMenuItemCount(Some(popup.0)) <= 0 {
            return None;
        }
        Some(Menu {
            hwnd,
            at,
            popup,
            handler,
            _view: view,
        })
    }
}

// Shell extensions may populate submenus lazily or draw their own items.
unsafe extern "system" fn forward(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: this subclass is installed only for the synchronous tracking
    // loop. The borrowed handler lives until after RemoveWindowSubclass.
    unsafe {
        if matches!(
            msg,
            WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
        ) {
            let handler = &*(data as *const IContextMenu);
            if let Ok(menu) = handler.cast::<IContextMenu3>() {
                let mut result = LRESULT::default();
                if menu.HandleMenuMsg2(msg, w, l, Some(&mut result)).is_ok() {
                    return result;
                }
            } else if msg != WM_MENUCHAR
                && let Ok(menu) = handler.cast::<IContextMenu2>()
                && menu.HandleMenuMsg(msg, w, l).is_ok()
            {
                return LRESULT(0);
            }
        }
        Shell::DefSubclassProc(hwnd, msg, w, l)
    }
}

impl Menu {
    pub(super) fn show(self) -> bool {
        // SAFETY: called on the creating thread. Shell command identifiers are
        // one-based, InvokeCommand expects their zero-based MAKEINTRESOURCE offset.
        unsafe {
            if !IsWindow(Some(self.hwnd)).as_bool() {
                return false;
            }
            let id = std::ptr::from_ref(&self.handler) as usize;
            let hooked = SetWindowSubclass(self.hwnd, Some(forward), id, id).as_bool();
            let command = TrackPopupMenu(
                self.popup.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                self.at.x,
                self.at.y,
                None,
                self.hwnd,
                None,
            )
            .0;
            if hooked {
                let _ = RemoveWindowSubclass(self.hwnd, Some(forward), id);
            }
            if !(1..=0x7fff).contains(&command) {
                return false;
            }
            let info = CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                hwnd: self.hwnd,
                lpVerb: PCSTR((command - 1) as usize as _),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            self.handler.InvokeCommand(&info).is_ok()
        }
    }
}

#[test]
#[ignore = "Requires an interactive Windows Shell desktop"]
fn shell_builds_local_file_selection_and_folder_menus_without_invoking_them() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let a = dir.join("документ.txt");
    let b = dir.join("two words.txt");
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&b, "b").unwrap();
    // SAFETY: this test owns its STA and drops all shell objects before teardown.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let owner = GetDesktopWindow();
        assert!(build(dir, &[&a], owner).is_some());
        assert!(build(dir, &[&a, &b], owner).is_some());
        assert!(build(dir, &[], owner).is_some());
        CoUninitialize();
    }
}
