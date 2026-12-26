//! GPUI's Windows backend maps both hand shapes to the arrow. Keep these
//! cursors local to the UI thread, without changing system cursor settings.
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateCursor, DestroyCursor, GetCursor, HCURSOR, IDC_ARROW, LoadCursorW, SetCursor,
};

struct Hand(HCURSOR);

impl Hand {
    fn new(closed: bool) -> Self {
        let mut mask = [u32::MAX; 32];
        let mut fill = [0u32; 32];
        let mut rect = |x: usize, y: usize, w: usize, h: usize| {
            for row in &mut fill[y..y + h] {
                *row |= ((1 << w) - 1) << (32 - x - w);
            }
        };
        // Outline four fingers, palm, thumb and wrist in a 32-pixel mask.
        for (i, top) in [7, 4, 5, 8].into_iter().enumerate() {
            let y = if closed { 11 + i / 2 } else { top };
            rect(9 + i * 4, y, 3, 18 - y);
        }
        rect(9, 15, 15, 7);
        rect(11, 21, 11, 3);
        rect(12, 24, 9, 3);
        for i in 0..7 {
            rect(4 + i, 14 + i, 4, 3);
        }
        for y in 1..31 {
            let bits = fill[y - 1] | fill[y] | fill[y + 1];
            mask[y] = (!(bits | bits << 1 | bits >> 1)).to_be();
        }
        // SAFETY: CreateCursor copies two 32x32 monochrome bitmaps.
        Self(unsafe {
            CreateCursor(
                std::ptr::null_mut(),
                15,
                16,
                32,
                32,
                mask.as_ptr().cast(),
                fill.map(u32::to_be).as_ptr().cast(),
            )
        })
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        // SAFETY: only non-shared cursors created by this thread are owned.
        if !self.0.is_null() {
            unsafe { DestroyCursor(self.0) };
        }
    }
}

pub(super) fn show(closed: Option<bool>) {
    thread_local! { static HANDS: [Hand; 2] = [Hand::new(false), Hand::new(true)]; }
    HANDS.with(|hands| {
        // SAFETY: the handles live until this thread exits. Never overwrite
        // another control's cursor when the grip loses hover.
        unsafe {
            let cursor = match closed {
                Some(closed) => hands[closed as usize].0,
                None if hands.iter().any(|hand| hand.0 == GetCursor()) => {
                    LoadCursorW(std::ptr::null_mut(), IDC_ARROW)
                }
                None => return,
            };
            if !cursor.is_null() {
                SetCursor(cursor);
            }
        }
    })
}
