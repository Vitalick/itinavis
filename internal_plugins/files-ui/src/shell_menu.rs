//! Explorer's context menu for real local shell items and folder backgrounds.
//! Each COM object stays in the apartment that created it.
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{collections::BTreeMap, path::Path};
use windows::{
    Foundation::Point,
    UI::Popups::{PopupMenu, UICommand},
    Win32::{
        Foundation::{
            E_ABORT, E_ILLEGAL_METHOD_CALL, ERROR_CANCELLED, HWND, LPARAM, LRESULT, POINT, S_OK,
            WPARAM,
        },
        System::Com::CoTaskMemFree,
        UI::{
            Shell::{self, Common::ITEMIDLIST, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HRESULT, HSTRING, Interface, PCSTR, PSTR},
};

// Warm shared shell extensions once, without touching the user's selection or
// passing any COM objects or window handles between threads.
#[cfg(not(any(test, feature = "test-support")))]
pub(super) fn preload() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("shell-menu".into())
            .spawn(warm_up);
    });
}

#[cfg(any(test, not(feature = "test-support")))]
fn warm_up() -> Option<()> {
    use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // SAFETY: this dedicated STA drops both menus before balancing its own
    // successful initialization. No UI is shown or command invoked.
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED).ok()?;
        // Activate WinRT factories too. Only the UI thread associates the
        // actual menu with a window, and the classic fallback works without them.
        drop(PopupMenu::new());
        drop(UICommand::new());
        let file = build(dir, &[&exe], HWND::default()).is_some();
        let folder = build(dir, &[], HWND::default()).is_some();
        RoUninitialize();
        (file && folder).then_some(())
    }
}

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

struct Menu {
    hwnd: HWND,
    popup: Popup,
    handler: IContextMenu,
    _view: Option<IShellView>,
}

fn owner_at_cursor(win: &Window) -> Option<(HWND, POINT)> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(win).ok()?.as_raw() else {
        return None;
    };
    let mut at = POINT::default();
    // SAFETY: the screen point is writable for the duration of this call.
    unsafe { GetCursorPos(&mut at).ok()? };
    Some((HWND(handle.hwnd.get() as _), at))
}

pub(super) fn prepare(
    dir: &Path,
    paths: &[&Path],
    win: &Window,
) -> Option<impl Future<Output = bool> + use<>> {
    let (hwnd, at) = owner_at_cursor(win)?;
    let cursor = win.mouse_position();
    let point = Point {
        X: cursor.x.into(),
        Y: cursor.y.into(),
    };
    let menu = build(dir, paths, hwnd)?;
    Some(menu.show(at, Some(point)))
}

pub(super) fn prepare_drive(
    root: &Path,
    win: &Window,
) -> Option<impl Future<Output = bool> + use<>> {
    let (hwnd, at) = owner_at_cursor(win)?;
    Some(build_drive(root, hwnd)?.show(at, None))
}

fn build_drive(root: &Path, hwnd: HWND) -> Option<Menu> {
    // A drive has a Shell parent ("This PC") but no filesystem parent.
    // Ask for the object itself so drive verbs such as Eject are available.
    // SAFETY: the UTF-16 name lives through parsing and both interfaces stay on this STA.
    let handler = unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(root.as_os_str()), None).ok()?;
        item.BindToHandler(None, &BHID_SFUIObject).ok()?
    };
    populate(hwnd, handler, None)
}

fn build(dir: &Path, paths: &[&Path], hwnd: HWND) -> Option<Menu> {
    // SAFETY: the owner is a live GPUI window or null during STA warm-up.
    // The UTF-16 paths and all relative identifiers outlive their respective calls.
    unsafe {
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
        populate(hwnd, handler, view)
    }
}

fn populate(hwnd: HWND, handler: IContextMenu, view: Option<IShellView>) -> Option<Menu> {
    // SAFETY: the owned popup outlives QueryContextMenu and is destroyed once on this STA.
    unsafe {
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
    // Keep the shell's localized name, enabled state and exact command ID.
    // Never invoke a verb inferred from the text of a menu item.
    fn quick_commands(&self) -> Vec<(u32, String)> {
        const VERBS: [&str; 7] = [
            "open",
            "cut",
            "copy",
            "paste",
            "delete",
            "properties",
            "refresh",
        ];
        let mut commands = BTreeMap::new();
        let menu = self.popup.0;
        // SAFETY: the popup and handler are live on this thread. GCS_VERBW
        // takes a wide buffer despite GetCommandString's byte-pointer ABI.
        unsafe {
            for pos in 0..GetMenuItemCount(Some(menu)) {
                let id = GetMenuItemID(menu, pos);
                if !(1..=0x7fff).contains(&id)
                    || GetMenuState(menu, pos as u32, MF_BYPOSITION) & (MF_DISABLED | MF_GRAYED).0
                        != 0
                {
                    continue;
                }
                let mut verb = [0u16; 128];
                if self
                    .handler
                    .GetCommandString(
                        (id - 1) as usize,
                        GCS_VERBW,
                        None,
                        PSTR(verb.as_mut_ptr().cast()),
                        verb.len() as u32,
                    )
                    .is_err()
                {
                    continue;
                }
                let name =
                    String::from_utf16_lossy(verb.split(|&v| v == 0).next().unwrap_or_default());
                let Some(rank) = VERBS.iter().position(|v| v.eq_ignore_ascii_case(&name)) else {
                    continue;
                };
                let mut text = [0u16; 256];
                let len = GetMenuStringW(menu, pos as u32, Some(&mut text), MF_BYPOSITION);
                if len > 0 {
                    let caption = String::from_utf16_lossy(&text[..len as usize]);
                    let caption = caption
                        .split('\t')
                        .next()
                        .unwrap_or_default()
                        .replace('&', "");
                    commands.entry(rank).or_insert((id, caption));
                }
            }
        }
        // WinRT accepts six commands. Reserve the last one for all extensions.
        commands.into_values().take(5).collect()
    }

    // None opens the full Shell menu. Dismissing a shown popup must not reopen it.
    async fn compact(&self, point: Point) -> Option<u32> {
        let popup = PopupMenu::new().ok()?;
        let init = popup.cast::<IInitializeWithWindow>().ok()?;
        // SAFETY: the GPUI window is owned by this UI thread.
        unsafe { init.Initialize(self.hwnd).ok()? };
        let quick = self.quick_commands();
        if quick.is_empty() {
            return None;
        }
        let commands = popup.Commands().ok()?;
        for (_, name) in &quick {
            commands
                .Append(&UICommand::Create(&HSTRING::from(name)).ok()?)
                .ok()?;
        }
        let more = itinavis::label("files.more_options");
        commands
            .Append(&UICommand::Create(&HSTRING::from(more)).ok()?)
            .ok()?;
        let chosen = match popup.ShowAsync(point).ok()?.await {
            Ok(chosen) => chosen,
            // Dismissal can return a successful null result (Error::empty)
            // or cancel the operation, leaving GetResults with no result to read.
            Err(error)
                if matches!(error.code(), S_OK | E_ABORT | E_ILLEGAL_METHOD_CALL)
                    || error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) =>
            {
                return Some(0);
            }
            Err(_) => return None,
        };
        let mut index = 0;
        if !commands.IndexOf(&chosen, &mut index).unwrap_or(false) {
            return Some(0);
        }
        quick.get(index as usize).map(|(id, _)| *id)
    }

    async fn show(self, at: POINT, compact_at: Option<Point>) -> bool {
        // SAFETY: IsWindow accepts a possibly stale handle.
        if !unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            return false;
        }
        let selected = match compact_at {
            Some(point) => self.compact(point).await,
            None => None,
        };
        // SAFETY: called on the creating thread. Shell command identifiers are
        // one-based, InvokeCommand expects their zero-based MAKEINTRESOURCE offset.
        unsafe {
            if !IsWindow(Some(self.hwnd)).as_bool() {
                return false;
            }
            let command = selected.unwrap_or_else(|| {
                let id = std::ptr::from_ref(&self.handler) as usize;
                let hooked = SetWindowSubclass(self.hwnd, Some(forward), id, id).as_bool();
                let command = TrackPopupMenu(
                    self.popup.0,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    at.x,
                    at.y,
                    None,
                    self.hwnd,
                    None,
                )
                .0;
                if hooked {
                    let _ = RemoveWindowSubclass(self.hwnd, Some(forward), id);
                }
                command as u32
            });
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
    assert!(std::thread::spawn(warm_up).join().unwrap().is_some());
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
        let menu = build(dir, &[&a], owner).unwrap();
        let commands = menu.quick_commands();
        assert!(!commands.is_empty() && commands.len() <= 5);
        assert!(
            commands
                .iter()
                .all(|(id, name)| (1..=0x7fff).contains(id) && !name.is_empty())
        );
        if let Ok(popup) = PopupMenu::new() {
            let list = popup.Commands().unwrap();
            for (_, name) in &commands {
                list.Append(&UICommand::Create(&HSTRING::from(name)).unwrap())
                    .unwrap();
            }
            let mut index = 0;
            assert!(list.IndexOf(&list.GetAt(0).unwrap(), &mut index).unwrap());
            assert_eq!(index, 0);
        }
        drop(menu);
        assert!(build(dir, &[&a, &b], owner).is_some());
        assert!(build(dir, &[], owner).is_some());
        let root = dir.ancestors().last().unwrap();
        let drive = build_drive(root, owner).unwrap();
        assert!(drive._view.is_none());
        assert!(GetMenuItemCount(Some(drive.popup.0)) > 0);
        drop(drive);
        CoUninitialize();
    }
}
