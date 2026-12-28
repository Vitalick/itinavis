//! GPUI ignores ExternalPaths on write and only reads the legacy filename list.
//! Finder exchanges one file URL per pasteboard item.
mod drag;
mod target;

use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSURL};
use std::{io, path::PathBuf};

#[cfg(not(test))]
pub(super) struct Clipboard;

#[cfg(not(test))]
impl super::FileClipboard for Clipboard {
    fn write(paths: &super::ExternalPaths, _: &mut super::App) -> io::Result<()> {
        write_paths(&NSPasteboard::generalPasteboard(), paths.paths())
    }

    fn read_native() -> Option<super::ExternalPaths> {
        read_paths(&NSPasteboard::generalPasteboard())
            .map(|paths| super::ExternalPaths(paths.into()))
    }
}

fn write_paths(board: &NSPasteboard, paths: &[PathBuf]) -> io::Result<()> {
    if paths.is_empty() || paths.iter().any(|path| !path.is_absolute()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Validate the entire selection before taking ownership of the clipboard.
    let urls = paths
        .iter()
        .map(|path| {
            NSURL::from_file_path(path)
                .map(ProtocolObject::<dyn NSPasteboardWriting>::from_retained)
                .ok_or(io::ErrorKind::InvalidInput)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let items = NSArray::from_retained_slice(&urls);
    board.clearContents();
    if !board.writeObjects(&items) {
        return Err(io::Error::other("NSPasteboard.writeObjects"));
    }
    Ok(())
}

fn read_paths(board: &NSPasteboard) -> Option<Vec<PathBuf>> {
    let items = board.pasteboardItems()?;
    if items.is_empty() {
        return None;
    }
    // SAFETY: AppKit exports this immutable file URL type on all supported Macs.
    let file_url = unsafe { NSPasteboardTypeFileURL };
    items
        .iter()
        .map(|item| {
            let text = item.stringForType(file_url)?;
            let url = NSURL::URLWithString(&text)?;
            if !url.isFileURL() {
                return None;
            }
            url.to_file_path().filter(|path| path.is_absolute())
        })
        .collect()
}

#[test]
fn finder_file_urls_round_trip_without_replacing_the_general_pasteboard() {
    let board = NSPasteboard::pasteboardWithUniqueName();
    let paths = [
        PathBuf::from("/tmp/путь с пробелами.txt"),
        PathBuf::from("/tmp/100% #1.txt"),
    ];
    for selection in [&paths[..1], &paths[..]] {
        write_paths(&board, selection).unwrap();
        assert_eq!(read_paths(&board).as_deref(), Some(selection));
    }
    let change = board.changeCount();
    assert!(write_paths(&board, &[]).is_err());
    assert!(write_paths(&board, &[paths[0].clone(), "relative".into()]).is_err());
    assert_eq!(board.changeCount(), change);
    board.clearContents();
    assert!(read_paths(&board).is_none());
}
