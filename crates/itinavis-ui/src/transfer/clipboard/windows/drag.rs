//! Start the Shell drag inside the source pane so the same image follows the entire gesture.
mod image;

use self::image::DragImage;
use super::DropFiles;
use crate::Workspace;
use gpui_kit::{Context, FileDragPaths, Window};
use itinavis::label;
use itinavis_files_ui::{DraggedFiles, FileDragMode};
use std::{io, rc::Rc};
use windows::Win32::{
    Foundation::{HGLOBAL, HWND},
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL},
        Ole::{CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE},
    },
    UI::{
        Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, VK_LBUTTON},
        Shell::{IDragSourceHelper2, SHCreateDataObject},
    },
};

impl super::super::FileDragPlatform for Workspace {
    type Target = HWND;
    const DRAG_MODE: FileDragMode = FileDragMode::NativeWithFallback;
    const LINK_ACTION: &'static str = "transfer.link";
    const LINK_CONFIRM: &'static str = "transfer.link_confirm";
    const LINK_ERROR: &'static str = "transfer.link_error";

    fn create_link(source: &std::path::Path, destination: &std::path::Path) -> io::Result<()> {
        use windows::{
            Win32::{
                Foundation::RPC_E_CHANGED_MODE,
                System::Com::{
                    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance,
                    CoInitializeEx, CoUninitialize, IPersistFile,
                },
                UI::Shell::{IShellLinkW, ShellLink},
            },
            core::{HSTRING, Interface},
        };
        let mut path = destination.as_os_str().to_owned();
        path.push(".lnk");
        let parent = destination.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let stage = tempfile::tempdir_in(parent)?;
        let temp = stage.path().join("shortcut.lnk");
        // SAFETY: all apartment-bound references are released on this worker before
        // balancing a successful initialization. Only publish a complete file.
        unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if init.is_err() && init != RPC_E_CHANGED_MODE {
                return Err(io::Error::other(windows_core::Error::from_hresult(init)));
            }
            let saved = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).and_then(
                |link: IShellLinkW| {
                    link.SetPath(&HSTRING::from(source.as_os_str()))?;
                    link.cast::<IPersistFile>()?
                        .Save(&HSTRING::from(temp.as_os_str()), true)
                },
            );
            if init.is_ok() {
                CoUninitialize();
            }
            saved.map_err(io::Error::other)?;
        }
        // MoveFileW never replaces an existing link, including on FAT volumes.
        let from = HSTRING::from(temp.as_os_str());
        let to = HSTRING::from(path.as_os_str());
        // SAFETY: both UTF-16 paths are terminated and live for the call.
        if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(from.as_ptr(), to.as_ptr()) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn install(win: &Window, cx: &Context<Self>) -> io::Result<Option<Self::Target>> {
        super::target::install(win, cx).map_err(io::Error::other)
    }

    fn start_native_drag(
        &mut self,
        target: Option<Self::Target>,
        files: &Rc<DraggedFiles>,
        paths: FileDragPaths,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A missing OLE target must not disable GPUI's pane-to-pane drag.
        let Some(hwnd) = target else {
            return;
        };
        if !cx.stop_active_drag(win) {
            return;
        }
        let origin = files.clone();
        let image = DragImage::new(&paths, win.scale_factor(), cx);
        // SHDoDragDrop pumps messages, including drops on our own windows. Run
        // it on the UI thread after GPUI has returned from its input callback.
        cx.spawn(async move |owner, cx| {
            // Only a drop during this synchronous OLE loop can be a return.
            // Never infer its origin from the file names or the destination.
            if owner
                .update(cx, |w, _| w.drag_origin = Some(origin))
                .is_err()
            {
                return;
            }
            let result = start_drag(hwnd, &paths, image.as_ref());
            let _ = owner.update(cx, |w, cx| {
                let source = w.drag_origin.take();
                if let Err(error) = result {
                    w.notice = Some(format!(
                        "{} · {error}",
                        label("transfer.actions.copy_error")
                    ));
                    cx.notify();
                } else if let Some(files) = source
                    && matches!(result, Ok(true))
                {
                    // Shell may optimize a move and return DROPEFFECT_NONE.
                    // Only refresh. Never delete originals based on an effect.
                    w.refresh_location(&files.folder, cx);
                }
            });
        })
        .detach();
    }
}

fn owns_gesture(hwnd: HWND) -> bool {
    // SAFETY: query this UI thread's mouse capture and button state.
    unsafe { GetCapture() == hwnd && GetKeyState(VK_LBUTTON.0.into()) < 0 }
}

fn start_drag(hwnd: HWND, paths: &FileDragPaths, image: Option<&DragImage>) -> io::Result<bool> {
    if !owns_gesture(hwnd) {
        return Ok(false);
    }
    let (data, effects) = match shell_data(paths) {
        Ok(data) => (data, allowed_effects()),
        // Keep simple file drops available for paths the Shell cannot parse.
        Err(_) => (data_object(paths)?, DROPEFFECT_COPY),
    };
    // SHDoDragDrop can provide a fallback if image creation failed.
    let _image = image.and_then(|image| prepare_drag_image(&data, image).ok());
    // COM calls may pump messages. Never release another window's capture.
    if !owns_gesture(hwnd) {
        return Ok(false);
    }
    // SAFETY: GPUI initialized OLE on this thread. The data object and
    // drag helper live until the native drag loop returns.
    unsafe {
        ReleaseCapture()?;
        // Keep the HRESULT to distinguish cancellation from optimized moves.
        use windows::core::{HRESULT, Interface};
        use windows_sys::Win32::{Foundation::DRAGDROP_S_CANCEL, UI::Shell::SHDoDragDrop};
        let mut effect = 0;
        let status = SHDoDragDrop(
            hwnd.0,
            data.as_raw(),
            std::ptr::null_mut(),
            effects.0,
            &mut effect,
        );
        HRESULT(status).ok()?;
        Ok(status != DRAGDROP_S_CANCEL && (effect == 0 || effect == DROPEFFECT_MOVE.0))
    }
}

fn prepare_drag_image(
    data: &IDataObject,
    image: &DragImage,
) -> windows::core::Result<IDragSourceHelper2> {
    use windows::Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{CLSID_DragDropHelper, DSH_ALLOWDROPDESCRIPTIONTEXT},
    };
    // SAFETY: the source and its helper stay on the window's OLE apartment.
    unsafe {
        let helper: IDragSourceHelper2 =
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
        helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32)?;
        image.attach(&helper, data)?;
        enable_shell_caption(data);
        Ok(helper)
    }
}

fn caption_format() -> Option<FORMATETC> {
    registered_format(windows_core::w!("IsShowingText"))
}

pub(super) fn registered_format(name: windows_core::PCWSTR) -> Option<FORMATETC> {
    use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
    // SAFETY: this registers a format name without opening the clipboard.
    let id = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
    (id != 0).then(|| FORMATETC {
        cfFormat: id as u16,
        ..file_format()
    })
}

// SetFlags allows descriptions, but the next Shell target also reads
// IsShowingText (a Win32 BOOL) when laying out its first drag image.
pub(super) fn enable_shell_caption(data: &IDataObject) {
    if let Some(format) = caption_format()
        && let Ok(value) = DropFiles::from_bytes(&1_i32.to_ne_bytes())
    {
        let _ = set_data(data, &format, value);
    }
}

// Explorer needs the Shell item identities (CIDA) to offer shortcuts. A bare
// CF_HDROP can carry the paths but does not support all Shell operations.
pub(super) fn shell_data(paths: &FileDragPaths) -> io::Result<IDataObject> {
    use windows::{
        Win32::UI::Shell::{
            BHID_DataObject, Common::ITEMIDLIST, ILCreateFromPathW, ILFree,
            SHCreateShellItemArrayFromIDLists,
        },
        core::HSTRING,
    };
    struct Pidl(*const ITEMIDLIST);
    impl Drop for Pidl {
        fn drop(&mut self) {
            // SAFETY: this is the unique owner of an ILCreateFromPathW result.
            unsafe { ILFree(Some(self.0)) }
        }
    }
    let mut items = Vec::with_capacity(paths.entries().len());
    for (path, _) in paths.entries() {
        // SAFETY: each HSTRING is live for the call. Keep all identifiers
        // alive until the Shell has built the array, including on failure.
        let id = unsafe { ILCreateFromPathW(&HSTRING::from(path.as_os_str())) };
        if id.is_null() {
            return Err(io::ErrorKind::NotFound.into());
        }
        items.push(Pidl(id));
    }
    let ids: Vec<_> = items.iter().map(|item| item.0).collect();
    // SAFETY: the PIDLs are absolute. The resulting object owns its data.
    unsafe {
        let array = SHCreateShellItemArrayFromIDLists(&ids)?;
        Ok(array.BindToHandler(None, &BHID_DataObject)?)
    }
}

pub(super) fn allowed_effects() -> DROPEFFECT {
    DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK
}

#[test]
#[ignore = "Requires Windows Shell drag images"]
fn first_drag_image_is_ready_before_entering_another_window() {
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize, ReleaseStgMedium};
    use windows_sys::Win32::System::{
        DataExchange::RegisterClipboardFormatW,
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    };
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("first.txt");
    let folder = temp.path().join("folder");
    std::fs::write(&file, "first").unwrap();
    std::fs::create_dir(&folder).unwrap();
    // SAFETY: the test owns all Shell objects on this STA. No window has
    // received a DragEnter and no actual drag or clipboard write occurs.
    unsafe {
        OleInitialize(None).unwrap();
        for (edge, paths) in [
            (64, FileDragPaths::new([(folder.clone(), true)])),
            (96, FileDragPaths::new([(file.clone(), false)])),
            (128, FileDragPaths::new([(file, false), (folder, true)])),
        ] {
            let data = shell_data(&paths).unwrap();
            let preview = DragImage::stock(&paths, edge).unwrap();
            let _image = prepare_drag_image(&data, &preview).unwrap();
            assert_eq!(caption_flag(&data), Some(1));
            let format = FORMATETC {
                cfFormat: RegisterClipboardFormatW(windows_core::w!("DragImageBits").as_ptr())
                    as u16,
                ..file_format()
            };
            let mut image = data.GetData(&format).expect("missing Shell drag image");
            // A cold Explorer can size SysDragImage to the bitmap alone.
            // Check the actual dimensions and hotspot published by the Shell.
            let mem = image.u.hGlobal.0;
            assert!(GlobalSize(mem) >= size_of::<[i32; 4]>());
            let bits = GlobalLock(mem).cast::<[i32; 4]>();
            assert!(!bits.is_null());
            let [width, height, x, y] = bits.read_unaligned();
            GlobalUnlock(mem);
            ReleaseStgMedium(&mut image);
            assert_eq!(x, edge / 2);
            assert!(y > edge, "caption overlaps the icon at {y}");
            // After its first drag Explorer provided another 436 x 56 px
            // at 150% scaling. The image must fit that tip without help.
            assert!((width - x) * 96 >= 436 * edge, "caption clipped at {width}");
            assert!(
                (height - y) * 96 >= 56 * edge,
                "caption clipped at {height}"
            );
        }
        OleUninitialize();
    }
}

#[cfg(test)]
pub(super) fn caption_flag(data: &IDataObject) -> Option<i32> {
    data_flag(data, windows_core::w!("IsShowingText"))
}

#[cfg(test)]
pub(super) fn data_flag(data: &IDataObject, name: windows_core::PCWSTR) -> Option<i32> {
    use windows::Win32::System::Ole::ReleaseStgMedium;
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    // SAFETY: this test reads its own data object on the OLE apartment.
    unsafe {
        let mut storage = data.GetData(&registered_format(name)?).ok()?;
        let mem = storage.u.hGlobal.0;
        assert!(GlobalSize(mem) >= size_of::<i32>());
        let value = GlobalLock(mem).cast::<i32>();
        assert!(!value.is_null());
        let flag = value.read_unaligned();
        GlobalUnlock(mem);
        ReleaseStgMedium(&mut storage);
        Some(flag)
    }
}

#[test]
#[ignore = "Requires the Windows Shell folder drop handler"]
fn shell_switches_between_move_copy_and_shortcut() {
    use std::fs;
    use windows::{
        Win32::{
            Foundation::POINTL,
            System::{
                Ole::{
                    DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropTarget, MK_ALT, OleInitialize,
                    OleUninitialize,
                },
                SystemServices::{MK_CONTROL, MK_LBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS},
            },
            UI::Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName},
        },
        core::HSTRING,
    };

    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("файл с пробелами.txt");
    let dest = temp.path().join("dest");
    fs::create_dir(&dest).unwrap();
    fs::write(&src, "file").unwrap();
    let paths = FileDragPaths::new([(src.clone(), false)]);
    // SAFETY: this STA only drops temporary files on a sibling Shell folder.
    unsafe {
        OleInitialize(None).unwrap();
        let folder: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(dest.as_os_str()), None).unwrap();
        let target: IDropTarget = folder.BindToHandler(None, &BHID_SFUIObject).unwrap();
        let point = POINTL::default();
        for (i, (keys, expected)) in [
            (MK_CONTROL, DROPEFFECT_COPY),
            (MODIFIERKEYS_FLAGS(MK_ALT), DROPEFFECT_LINK),
            (MK_SHIFT, DROPEFFECT_MOVE),
            (MODIFIERKEYS_FLAGS(0), DROPEFFECT_MOVE),
        ]
        .into_iter()
        .enumerate()
        {
            let data = shell_data(&paths).unwrap();
            let mut effect = allowed_effects();
            target
                .DragEnter(&data, MK_LBUTTON, point, &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_MOVE, "same drive");
            effect = allowed_effects();
            target
                .DragOver(MK_LBUTTON | keys, point, &mut effect)
                .unwrap();
            assert_eq!(effect, expected, "hover {i}");
            effect = allowed_effects();
            target.Drop(&data, keys, point, &mut effect).unwrap();
            assert_eq!(src.exists(), expected != DROPEFFECT_MOVE, "original {i}");
            let mut files = fs::read_dir(&dest).unwrap();
            let path = files.next().unwrap().unwrap().path();
            assert!(files.next().is_none());
            if expected == DROPEFFECT_LINK {
                assert_eq!(path.extension().unwrap(), "lnk");
            } else {
                assert_eq!(fs::read(&path).unwrap(), b"file");
            }
            if expected == DROPEFFECT_MOVE {
                fs::rename(path, &src).unwrap();
            } else {
                fs::remove_file(path).unwrap();
            }
        }
        drop(target);
        drop(folder);
        OleUninitialize();
    }
}

pub(super) fn file_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

pub(super) fn data_object(paths: &FileDragPaths) -> io::Result<IDataObject> {
    let files = DropFiles::new(paths.entries().iter().map(|(path, _)| path))?;
    // SAFETY: GPUI initializes OLE on the UI thread.
    let data: IDataObject = unsafe { SHCreateDataObject(None, None, None::<&IDataObject>)? };
    set_data(&data, &file_format(), files)?;
    Ok(data)
}

pub(super) fn set_data(data: &IDataObject, format: &FORMATETC, files: DropFiles) -> io::Result<()> {
    let storage = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 {
            hGlobal: HGLOBAL(files.0),
        },
        ..Default::default()
    };
    // SAFETY: the movable HGLOBAL is initialized for this clipboard format.
    // SetData takes ownership only on success. No clipboard access is needed.
    unsafe {
        data.SetData(format, &storage, true)?;
        std::mem::forget(files);
        Ok(())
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
                let data = shell_data(&paths).unwrap();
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
