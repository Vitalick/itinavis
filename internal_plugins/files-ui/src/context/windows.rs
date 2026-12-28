//! Explorer's context menu for real local shell items and folder backgrounds.
//! Each COM object stays in the apartment that created it.
use super::{FileContextMenu, FilePane};
use crate::drives::DriveTarget;
use gpui_kit::{Pixels, Point, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::ClientToScreen,
        System::Com::CoTaskMemFree,
        UI::{
            Shell::{self, Common::ITEMIDLIST, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCSTR},
};

mod theme;
#[cfg(test)]
mod theme_test;

// Explorer resolves every selected item relative to its containing directory.
fn shell_menu_directory<'a>(folder: &'a Path, path: Option<&Path>) -> &'a Path {
    if path == Some(folder) {
        folder.parent().unwrap_or(folder)
    } else {
        folder
    }
}

impl FileContextMenu for FilePane {
    const DEFAULT_SYSTEM_MENU: bool = true;
    const COPY_LOCAL_FILES: bool = true;

    #[cfg(not(any(test, feature = "test-support")))]
    fn preload_menu() {
        preload();
    }

    fn show_system_menu(
        &self,
        path: Option<&Path>,
        win: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> bool {
        use gpui_kit::component::ActiveTheme;
        let paths = self.menu_paths(path);
        let folder = self.folder.path.clone();
        let anchor = win
            .last_input_was_keyboard()
            .then(|| self.context_menu_anchor())
            .flatten();
        let directory = shell_menu_directory(&folder, path);
        let Some(show) = prepare(directory, &paths, win, anchor, cx.theme().is_dark()) else {
            return false;
        };
        // TrackPopupMenu spins a native message loop. Release all GPUI window
        // and entity borrows before entering it.
        cx.spawn(async move |owner, cx| {
            if show.await {
                let _ = owner.update(cx, |p, cx| {
                    if p.folder.path == folder
                        && p.ready()
                        && p.folder.source.local_staging()
                        && !p.folder.source.is_remote()
                    {
                        p.reload(cx);
                    }
                });
            }
        })
        .detach();
        true
    }
}

// Warm shared shell extensions once, without touching the user's selection or
// passing any COM objects or window handles between threads.
#[cfg(not(any(test, feature = "test-support")))]
fn preload() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("shell-menu".into())
            .spawn(warm_up);
    });
}

#[cfg(any(test, not(feature = "test-support")))]
fn warm_up() -> Option<()> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // SAFETY: this dedicated STA drops both menus before balancing its own
    // successful initialization. No UI is shown or command invoked.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let file = build(dir, &[&exe], HWND::default()).is_some();
        let folder = build(dir, &[], HWND::default()).is_some();
        CoUninitialize();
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

fn menu_owner(win: &Window, anchor: Option<Point<Pixels>>) -> Option<(HWND, POINT)> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(win).ok()?.as_raw() else {
        return None;
    };
    let hwnd = HWND(handle.hwnd.get() as _);
    let mut at = POINT::default();
    // SAFETY: win keeps the HWND alive. Both calls write to a local POINT.
    unsafe {
        if let Some(anchor) = anchor {
            at.x = (f32::from(anchor.x) * win.scale_factor()).round() as i32;
            at.y = (f32::from(anchor.y) * win.scale_factor()).round() as i32;
            ClientToScreen(hwnd, &mut at).ok().ok()?;
        } else {
            GetCursorPos(&mut at).ok()?;
        }
    }
    Some((hwnd, at))
}

fn prepare(
    dir: &Path,
    paths: &[&Path],
    win: &Window,
    anchor: Option<Point<Pixels>>,
    dark: bool,
) -> Option<impl Future<Output = bool> + use<>> {
    let (hwnd, at) = menu_owner(win, anchor)?;
    let menu = build(dir, paths, hwnd)?;
    Some(async move { menu.show(at, dark) })
}

fn child(folder: &IShellFolder, dir: &Path, path: &Path, hwnd: HWND) -> Option<Child> {
    if path.parent()? != dir {
        return None;
    }
    let mut id = Child(std::ptr::null_mut());
    // SAFETY: ParseDisplayName writes into our owned PIDL slot.
    unsafe {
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
    }
    (!id.0.is_null()).then_some(id)
}

pub(crate) fn prepare_drive(
    target: &DriveTarget,
    win: &Window,
    dark: bool,
) -> Option<impl Future<Output = bool> + use<>> {
    let (hwnd, at) = menu_owner(win, None)?;
    let menu = build_drive(target, hwnd)?;
    Some(async move { menu.show(at, dark) })
}

fn build_drive(target: &DriveTarget, hwnd: HWND) -> Option<Menu> {
    // A drive has a Shell parent ("This PC") but no filesystem parent.
    // Ask for the object itself so drive verbs such as Eject are available.
    // SAFETY: the UTF-16 name lives through parsing and both interfaces stay on this STA.
    let handler = unsafe {
        let item: IShellItem = match target {
            DriveTarget::Volume(root) => {
                SHCreateItemFromParsingName(&HSTRING::from(root.as_os_str()), None)
            }
            DriveTarget::Computer => {
                SHGetKnownFolderItem(&FOLDERID_ComputerFolder, KF_FLAG_DEFAULT, None)
            }
            DriveTarget::Trash => {
                SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)
            }
        }
        .ok()?;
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
                ids.push(child(&folder, dir, path, hwnd)?);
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
    fn track(&self, at: POINT, dark: bool) -> u32 {
        // SAFETY: tracking and subclassing are synchronous on the owning STA.
        unsafe {
            if !IsWindow(Some(self.hwnd)).as_bool() {
                return 0;
            }
            let _theme = theme::MenuTheme::apply(dark);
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
        }
    }

    fn show(self, at: POINT, dark: bool) -> bool {
        let command = self.track(at, dark);
        // SAFETY: Shell command identifiers are one-based, InvokeCommand
        // expects their zero-based MAKEINTRESOURCE offset on the same STA.
        unsafe {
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
        assert!(GetMenuItemCount(Some(menu.popup.0)) > 0);
        drop(menu);
        let folder = dir.join("folder");
        std::fs::create_dir(&folder).unwrap();
        let directory = shell_menu_directory(&folder, Some(&folder));
        assert_eq!(directory, dir);
        assert!(build(directory, &[&folder], owner).is_some());
        assert!(build(dir, &[&a, &b], owner).is_some());
        assert!(build(dir, &[], owner).is_some());
        let root = dir.ancestors().last().unwrap();
        for target in [
            DriveTarget::Volume(root.into()),
            DriveTarget::Computer,
            DriveTarget::Trash,
        ] {
            let menu = build_drive(&target, owner).unwrap();
            assert!(menu._view.is_none());
            assert!(GetMenuItemCount(Some(menu.popup.0)) > 0);
        }
        CoUninitialize();
    }
}

#[test]
#[ignore = "Opens and dismisses real Windows Shell menus for temporary items"]
fn full_shell_menu_for_file_folder_and_multiple_selection() {
    use windows::{
        Win32::System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        },
        core::{PSTR, w},
    };

    unsafe extern "system" fn dismiss(
        hwnd: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
        _: usize,
        data: usize,
    ) -> LRESULT {
        // SAFETY: this test owns the hidden window and its counter until
        // after the synchronous popup and subclass have both been removed.
        unsafe {
            if msg == WM_INITMENUPOPUP {
                *(data as *mut i32) = GetMenuItemCount(Some(HMENU(w.0 as _)));
                let _ = EndMenu();
                return LRESULT(0);
            }
            Shell::DefSubclassProc(hwnd, msg, w, l)
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let a = dir.join("документ.txt");
    let b = dir.join("two words.txt");
    let folder = dir.join("folder");
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&b, "b").unwrap();
    std::fs::create_dir(&folder).unwrap();
    // SAFETY: the test owns its STA, window and all local COM objects.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("Itinavis test"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        for paths in [
            vec![a.as_path()],
            vec![folder.as_path()],
            vec![a.as_path(), b.as_path()],
        ] {
            let menu = build(dir, &paths, hwnd).unwrap();
            let count = GetMenuItemCount(Some(menu.popup.0));
            assert!(
                (0..count).any(|pos| {
                    let id = GetMenuItemID(menu.popup.0, pos);
                    let mut verb = [0u16; 128];
                    (1..=0x7fff).contains(&id)
                        && menu
                            .handler
                            .GetCommandString(
                                (id - 1) as usize,
                                GCS_VERBW,
                                None,
                                PSTR(verb.as_mut_ptr().cast()),
                                verb.len() as u32,
                            )
                            .is_ok()
                        && String::from_utf16_lossy(&verb)
                            .trim_end_matches('\0')
                            .eq_ignore_ascii_case("copy")
                }),
                "Copy is missing"
            );
            let mut shown = 0i32;
            assert!(
                SetWindowSubclass(
                    hwnd,
                    Some(dismiss),
                    1,
                    std::ptr::from_mut(&mut shown) as usize
                )
                .as_bool()
            );
            assert!(!menu.show(POINT { x: 32, y: 32 }, false));
            assert!(RemoveWindowSubclass(hwnd, Some(dismiss), 1).as_bool());
            assert!(shown > 5);
            eprintln!("{} selected, {shown} Shell entries", paths.len());
        }
        // Copy the same two relative identifiers without replacing the user's clipboard.
        {
            let root: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(dir.as_os_str()), None).unwrap();
            let parent: IShellFolder = root.BindToHandler(None, &BHID_SFObject).unwrap();
            let ids = [&a, &b].map(|path| child(&parent, dir, path, hwnd).unwrap());
            let items = ids.each_ref().map(|id| id.0.cast_const());
            let selection: windows::Win32::System::Com::IDataObject =
                parent.GetUIObjectOf(hwnd, &items, None).unwrap();
            let destination: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(folder.as_os_str()), None).unwrap();
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_ALL).unwrap();
            operation.SetOperationFlags(FOF_NO_UI).unwrap();
            operation.CopyItems(&selection, &destination).unwrap();
            operation.PerformOperations().unwrap();
            for path in [&a, &b] {
                assert_eq!(
                    std::fs::read(folder.join(path.file_name().unwrap())).unwrap(),
                    std::fs::read(path).unwrap()
                );
            }
        }
        DestroyWindow(hwnd).unwrap();
        CoUninitialize();
    }
}
