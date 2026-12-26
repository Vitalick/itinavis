use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeString};
use objc2_foundation::{NSData, NSString};
pub(super) struct Platform;

impl super::StyledClipboard for Platform {
    const AVAILABLE: bool = true;
    const COPY_SHORTCUT: &'static str = "Ctrl+C";
    const PASTE_SHORTCUT: &'static str = "Ctrl+V";
    fn write(text: &str, html: &str) -> bool {
        write(&NSPasteboard::generalPasteboard(), text, html)
    }
}

fn write(board: &NSPasteboard, text: &str, html: &str) -> bool {
    // SAFETY: immutable pasteboard type constants exported by AppKit.
    let (plain, rich) = unsafe { (NSPasteboardTypeString, NSPasteboardTypeHTML) };
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), plain)
        && board.setData_forType(Some(&NSData::with_bytes(html.as_bytes())), rich)
}

#[test]
fn private_board_contains_plain_text_and_html() {
    let board = NSPasteboard::pasteboardWithUniqueName();
    assert!(write(&board, "пример", "<b>пример</b>"));
    // SAFETY: AppKit constants, see write.
    let (plain, rich) = unsafe { (NSPasteboardTypeString, NSPasteboardTypeHTML) };
    assert_eq!(board.stringForType(plain).unwrap().to_string(), "пример");
    assert_eq!(
        board.dataForType(rich).unwrap().to_vec(),
        "<b>пример</b>".as_bytes()
    );
    board.clearContents();
}
