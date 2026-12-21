use super::*;
use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC, ScreenToClient},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    },
    core::w,
};

thread_local! {
    static BACKGROUND: Cell<Option<u32>> = const { Cell::new(None) };
}

// Sample the rendered popup on the menu's own thread after the opening
// animation. Never read a different window, even if the menu lost focus.
unsafe extern "system" fn sample(owner: HWND, _: u32, id: usize, _: u32) {
    // SAFETY: the owner and menu remain alive until track returns. The
    // popup DC is borrowed only here and released before dismissing it.
    unsafe {
        let _ = KillTimer(Some(owner), id);
        let mut rect = RECT::default();
        if GetMenuItemRect(None, HMENU(id as _), 0, &mut rect).is_ok() {
            let mut at = POINT {
                x: (rect.left + rect.right) / 2,
                y: (rect.top + rect.bottom) / 2,
            };
            let popup = WindowFromPoint(at);
            let mut class = [0; 32];
            let len = GetClassNameW(popup, &mut class);
            if GetWindowThreadProcessId(popup, None) == GetWindowThreadProcessId(owner, None)
                && String::from_utf16_lossy(&class[..len as usize]) == "#32768"
                && ScreenToClient(popup, &mut at).as_bool()
            {
                let dc = GetDC(Some(popup));
                let mut colors = [-8, -4, 0, 4, 8].map(|dx| GetPixel(dc, at.x + dx, at.y).0);
                ReleaseDC(Some(popup), dc);
                colors.sort_unstable();
                if colors[2] != u32::MAX {
                    BACKGROUND.set(Some(colors[2]));
                }
            }
        }
        let _ = EndMenu();
    }
}

#[test]
#[ignore = "Requires an interactive Windows desktop with standard contrast"]
fn shell_popups_follow_theme_changes_on_the_same_window() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let file = dir.join("sample.txt");
    let folder = dir.join("folder");
    std::fs::write(&file, "sample").unwrap();
    std::fs::create_dir(&folder).unwrap();
    // SAFETY: this test owns its STA and hidden owner. Only track the menu,
    // never invoke a Shell command, even in case of an accidental click.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let owner = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("Itinavis theme test"),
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
        let mut results = Vec::new();
        for dark in [true, false, true] {
            for (kind, menu) in [
                ("file", build(dir, &[&file], owner)),
                ("folder", build(dir, &[&folder], owner)),
                ("selection", build(dir, &[&file, &folder], owner)),
                ("background", build(dir, &[], owner)),
                (
                    "drive",
                    build_drive(
                        &DriveTarget::Volume(dir.ancestors().last().unwrap().into()),
                        owner,
                    ),
                ),
                ("computer", build_drive(&DriveTarget::Computer, owner)),
                ("trash", build_drive(&DriveTarget::Trash, owner)),
            ] {
                let menu = menu.unwrap();
                BACKGROUND.set(None);
                let Popup(handle) = &menu.popup;
                let timer = SetTimer(Some(owner), handle.0 as usize, 350, Some(sample));
                assert_ne!(timer, 0);
                menu.track(POINT { x: 40, y: 40 }, dark);
                let _ = KillTimer(Some(owner), timer);
                let color = BACKGROUND
                    .get()
                    .expect("could not read the open Shell popup");
                eprintln!("{kind} dark={dark} COLORREF={color:06x}");
                results.push((kind, dark, color));
            }
        }
        DestroyWindow(owner).unwrap();
        CoUninitialize();
        for (kind, dark, color) in results {
            assert_eq!(color & 0xff < 128, dark, "{kind} COLORREF={color:06x}");
        }
    }
}
