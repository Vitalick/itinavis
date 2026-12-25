use unicode_segmentation::UnicodeSegmentation as _;
use unicode_width::UnicodeWidthChar as _;

const IS_WIDE: u8 = 0b1000_0000;
const IS_WIDE_CONTINUATION: u8 = 0b0100_0000;
const LEN_BITS: u8 = 0b0011_1111;

// Keep ordinary scrollback cells at 32 bytes. Longer emoji sequences
// (e.g. families) spill to a bounded buffer only when necessary.
const INLINE_BYTES: usize = 15;
const CONTENT_BYTES: usize = LEN_BITS as usize;

#[derive(Clone, Debug, Eq, PartialEq)]
enum Contents {
    Inline([u8; INLINE_BYTES]),
    Extended(Box<[u8; CONTENT_BYTES]>),
}

impl Contents {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Inline(bytes) => bytes,
            Self::Extended(bytes) => bytes.as_slice(),
        }
    }

    fn reserve(&mut self, len: usize) -> &mut [u8] {
        if let Self::Inline(bytes) = self {
            if len > INLINE_BYTES {
                let mut extended = Box::new([0; CONTENT_BYTES]);
                extended[..INLINE_BYTES].copy_from_slice(bytes);
                *self = Self::Extended(extended);
            }
        }
        match self {
            Self::Inline(bytes) => bytes,
            Self::Extended(bytes) => bytes.as_mut_slice(),
        }
    }
}

/// Represents a single terminal cell.
#[derive(Clone, Debug, Eq)]
pub struct Cell {
    contents: Contents,
    len: u8,
    attrs: crate::attrs::Attrs,
}
const _: () = assert!(std::mem::size_of::<Cell>() <= 32);

impl PartialEq<Self> for Cell {
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        if self.attrs != other.attrs {
            return false;
        }
        self.contents.bytes()[..self.len()] == other.contents.bytes()[..self.len()]
    }
}

impl Cell {
    pub(crate) fn new() -> Self {
        Self {
            contents: Contents::Inline([0; INLINE_BYTES]),
            len: 0,
            attrs: crate::attrs::Attrs::default(),
        }
    }

    /// Whether this cell requests blinking (SGR 5 or 6).
    #[must_use]
    pub fn blink(&self) -> bool {
        self.attrs.blink()
    }

    fn len(&self) -> usize {
        usize::from(self.len & LEN_BITS)
    }

    pub(crate) fn set(&mut self, c: char, a: crate::attrs::Attrs) {
        self.len = 0;
        self.append_char(0, c);
        self.set_wide(c.width().unwrap_or(1) > 1);
        self.attrs = a;
    }

    pub(crate) fn try_append(&mut self, c: char, zero_width: bool) -> bool {
        let len = self.len();
        if len + c.len_utf8() > CONTENT_BYTES {
            return false;
        }
        if len == 0 {
            if !zero_width {
                return false;
            }
            self.append_char(0, ' ');
        }
        // Only these emoji continuations have a positive width of their
        // own. Leave ordinary text and its existing cell widths alone.
        if !zero_width
            && !matches!(c, '\u{1f1e6}'..='\u{1f1ff}' | '\u{1f3fb}'..='\u{1f3ff}')
            && !self.contents().ends_with('\u{200d}')
        {
            return false;
        }
        self.append_char(self.len(), c);
        if !zero_width && self.contents().graphemes(true).nth(1).is_some() {
            self.len -= u8::try_from(c.len_utf8()).unwrap();
            return false;
        }
        true
    }

    // Writes bytes representing c at start
    // Requires caller to verify start + c.len_utf8() <= CONTENT_BYTES.
    fn append_char(&mut self, start: usize, c: char) {
        let bytes = self.contents.reserve(start + c.len_utf8());
        c.encode_utf8(&mut bytes[start..]);
        self.len += u8::try_from(c.len_utf8()).unwrap();
    }

    pub(crate) fn clear(&mut self, attrs: crate::attrs::Attrs) {
        self.len = 0;
        self.attrs = attrs;
    }

    /// Returns the text contents of the cell.
    ///
    /// Can include combining characters or an entire emoji sequence.
    // Since contents has been constructed by appending chars encoded as UTF-8 it will be valid UTF-8
    #[allow(clippy::missing_panics_doc)]
    #[must_use]
    pub fn contents(&self) -> &str {
        std::str::from_utf8(&self.contents.bytes()[..self.len()]).unwrap()
    }

    /// Returns whether the cell contains any text data.
    #[must_use]
    pub fn has_contents(&self) -> bool {
        self.len() > 0
    }

    /// Returns whether the text data in the cell represents a wide character.
    #[must_use]
    pub fn is_wide(&self) -> bool {
        self.len & IS_WIDE != 0
    }

    /// Returns whether the cell contains the second half of a wide character
    /// (in other words, whether the previous cell in the row contains a wide
    /// character)
    #[must_use]
    pub fn is_wide_continuation(&self) -> bool {
        self.len & IS_WIDE_CONTINUATION != 0
    }

    pub(crate) fn set_wide(&mut self, wide: bool) {
        if wide {
            self.len |= IS_WIDE;
        } else {
            self.len &= !IS_WIDE;
        }
    }

    pub(crate) fn set_wide_continuation(&mut self, wide: bool) {
        if wide {
            self.len |= IS_WIDE_CONTINUATION;
        } else {
            self.len &= !IS_WIDE_CONTINUATION;
        }
    }

    pub(crate) fn attrs(&self) -> &crate::attrs::Attrs {
        &self.attrs
    }

    /// Returns the foreground color of the cell.
    #[must_use]
    pub fn fgcolor(&self) -> crate::Color {
        self.attrs.fgcolor
    }

    /// Returns the background color of the cell.
    #[must_use]
    pub fn bgcolor(&self) -> crate::Color {
        self.attrs.bgcolor
    }

    /// Returns whether the cell should be rendered with the bold text
    /// attribute.
    #[must_use]
    pub fn bold(&self) -> bool {
        self.attrs.bold()
    }

    /// Returns whether the cell should be rendered with the dim text
    /// attribute.
    #[must_use]
    pub fn dim(&self) -> bool {
        self.attrs.dim()
    }

    /// Returns whether the cell should be rendered with the italic text
    /// attribute.
    #[must_use]
    pub fn italic(&self) -> bool {
        self.attrs.italic()
    }

    /// Returns whether the cell should be rendered with the underlined text
    /// attribute.
    #[must_use]
    pub fn underline(&self) -> bool {
        self.attrs.underline()
    }

    /// Returns whether the cell should be rendered with the inverse text
    /// attribute.
    #[must_use]
    pub fn inverse(&self) -> bool {
        self.attrs.inverse()
    }
}
