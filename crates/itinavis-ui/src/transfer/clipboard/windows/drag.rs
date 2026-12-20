//! GPUI 0.1.22 accepts Windows file drops but has no outgoing Windows drag source.
use super::DropFiles;
use crate::Workspace;
use gpui_kit::{Context, FileDragPaths, Window};
use itinavis::label;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{io, sync::Arc};
use windows::Win32::{
    Foundation::{HGLOBAL, HWND},
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL},
        Ole::{CF_HDROP, DROPEFFECT_COPY, IDropSource},
    },
    UI::{
        Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, VK_LBUTTON},
        Shell::{SHCreateDataObject, SHDoDragDrop},
    },
};

impl Workspace {
    pub(crate) fn drag_files_out(
        &mut self,
        paths: &Arc<FileDragPaths>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A return to this window is delivered by OLE as a fresh ExternalPaths drop.
        if !cx.stop_active_drag(win) {
            return;
        }
        #[cfg(test)]
        if cx.has_global::<crate::transfer::notifications::OutgoingFiles>() {
            cx.global_mut::<crate::transfer::notifications::OutgoingFiles>()
                .0
                .push(paths.as_ref().clone());
            return;
        }
        let Ok(handle) = HasWindowHandle::window_handle(win) else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        let paths = paths.clone();
        // SHDoDragDrop pumps messages, including drops on our own windows. Run
        // it on the UI thread after GPUI has returned from its input callback.
        cx.spawn(async move |owner, cx| {
            if let Err(error) = start_drag(hwnd, &paths) {
                let _ = owner.update(cx, |w, cx| {
                    w.notice = Some(format!(
                        "{} · {error}",
                        label("transfer.actions.copy_error")
                    ));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

fn start_drag(hwnd: HWND, paths: &FileDragPaths) -> io::Result<()> {
    let data = data_object(paths)?;
    // SAFETY: GPUI initializes OLE on this thread. Check that the source
    // still owns the gesture before handing mouse capture to the Shell.
    unsafe {
        if GetCapture() != hwnd || GetKeyState(VK_LBUTTON.0.into()) >= 0 {
            return Ok(());
        }
        ReleaseCapture()?;
        SHDoDragDrop(Some(hwnd), &data, None::<&IDropSource>, DROPEFFECT_COPY)?;
    }
    Ok(())
}

fn file_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

fn data_object(paths: &FileDragPaths) -> io::Result<IDataObject> {
    let files = DropFiles::new(paths.entries().iter().map(|(path, _)| path))?;
    let storage = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 {
            hGlobal: HGLOBAL(files.0),
        },
        ..Default::default()
    };
    // SAFETY: CF_HDROP owns a movable, double-NUL-terminated UTF-16 list.
    // SetData takes ownership only on success. No clipboard access is needed.
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None::<&IDataObject>)?;
        data.SetData(&file_format(), &storage, true)?;
        std::mem::forget(files);
        Ok(data)
    }
}

#[test]
fn explorer_can_read_the_outgoing_drag_without_the_clipboard() {
    use std::path::PathBuf;
    use windows::Win32::{
        System::Ole::{OleInitialize, OleUninitialize, ReleaseStgMedium},
        UI::Shell::{DragQueryFileW, HDROP},
    };

    let paths = FileDragPaths::new([
        (PathBuf::from(r"C:\папка\a b.txt"), false),
        (PathBuf::from(r"D:\другая папка"), true),
    ]);
    // SAFETY: this test initializes its own STA and releases both the returned
    // storage medium and the data object before leaving the apartment.
    unsafe {
        OleInitialize(None).unwrap();
        let data = data_object(&paths).unwrap();
        let mut storage = data.GetData(&file_format()).unwrap();
        assert_eq!(storage.tymed, TYMED_HGLOBAL.0 as u32);
        let drop_files = HDROP(storage.u.hGlobal.0);
        assert_eq!(DragQueryFileW(drop_files, u32::MAX, None), 2);
        for (i, (path, _)) in paths.entries().iter().enumerate() {
            let mut buffer = [0; 256];
            let len = DragQueryFileW(drop_files, i as u32, Some(&mut buffer));
            assert_eq!(
                String::from_utf16(&buffer[..len as usize]).unwrap(),
                path.to_str().unwrap()
            );
        }
        ReleaseStgMedium(&mut storage);
        drop(data);
        OleUninitialize();
    }
}

#[test]
#[ignore = "Requires the Windows Shell folder drop handler"]
fn windows_shell_accepts_file_and_folder_after_cancel() {
    use std::fs;
    use windows::{
        Win32::{
            Foundation::POINTL,
            System::{
                Ole::{IDropTarget, OleInitialize, OleUninitialize},
                SystemServices::MK_LBUTTON,
            },
            UI::Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName},
        },
        core::HSTRING,
    };

    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("source");
    let items = [
        ("с пробелами.txt", false),
        ("b.txt", false),
        ("папка", true),
        ("dir", true),
    ];
    let content = |base: &std::path::Path, name: &str, folder: bool| {
        let path = base.join(name);
        if folder {
            path.join("nested.txt")
        } else {
            path
        }
    };
    for (name, folder) in items {
        let path = content(&src, name, folder);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }
    for (i, rows) in [
        &items[..1],
        &items[..2],
        &items[2..3],
        &items[2..],
        &items[..],
    ]
    .into_iter()
    .enumerate()
    {
        let dest = temp.path().join(i.to_string());
        fs::create_dir(&dest).unwrap();
        let paths = FileDragPaths::new(rows.iter().map(|&(name, folder)| (src.join(name), folder)));
        // SAFETY: bind the Shell handler for an empty temporary directory on
        // this STA. Both operations are copy-only and use real local files.
        unsafe {
            OleInitialize(None).unwrap();
            let folder: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(dest.as_os_str()), None).unwrap();
            let target: IDropTarget = folder.BindToHandler(None, &BHID_SFUIObject).unwrap();
            let point = POINTL::default();
            for cancel in [true, false] {
                let data = data_object(&paths).unwrap();
                let mut effect = DROPEFFECT_COPY;
                target
                    .DragEnter(&data, MK_LBUTTON, point, &mut effect)
                    .unwrap();
                assert_eq!(effect, DROPEFFECT_COPY);
                if cancel {
                    target.DragLeave().unwrap();
                    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
                } else {
                    target
                        .Drop(&data, Default::default(), point, &mut effect)
                        .unwrap();
                    assert_eq!(effect, DROPEFFECT_COPY);
                }
            }
            drop(target);
            drop(folder);
            OleUninitialize();
        }
        assert_eq!(fs::read_dir(&dest).unwrap().count(), rows.len());
        for &(name, folder) in rows {
            for base in [&src, &dest] {
                assert_eq!(
                    fs::read(content(base, name, folder)).unwrap(),
                    name.as_bytes()
                );
            }
        }
    }
}
