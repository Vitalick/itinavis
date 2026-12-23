//! The VT parser always receives UTF-8. Recording and hex inspection run before conversion.
mod dos;
use encoding_rs::{self as rs, Decoder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

macro_rules! encodings {
    ($($(#[$attr:meta])* $id:ident => $name:literal, $codec:expr;)+) => {
        #[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub(crate) enum Encoding { $($(#[$attr])* $id),+ }
        impl Encoding {
            pub(crate) const ALL: &[Self] = &[$(Self::$id),+];
            pub(crate) fn name(self) -> &'static str {
                match self { $(Self::$id => $name),+ }
            }
            fn codec(self) -> Option<&'static rs::Encoding> {
                match self { $(Self::$id => $codec),+ }
            }
        }
    };
}

encodings! {
    #[default] Utf8 => "Unicode (UTF-8)", Some(rs::UTF_8);
    Utf16Le => "Unicode (UTF-16LE)", Some(rs::UTF_16LE);
    Utf16Be => "Unicode (UTF-16BE)", Some(rs::UTF_16BE);
    Utf32Le => "Unicode (UTF-32LE)", None;
    Utf32Be => "Unicode (UTF-32BE)", None;
    MacRoman => "Mac OS Roman", Some(rs::MACINTOSH);
    Latin1 => "ISO Latin 1 (ISO-8859-1)", None;
    Latin3 => "ISO Latin 3 (ISO-8859-3)", Some(rs::ISO_8859_3);
    Latin9 => "ISO Latin 9 (ISO-8859-15)", Some(rs::ISO_8859_15);
    Dos437 => "DOS (IBM437)", None;
    Dos850 => "DOS Latin 1 (IBM850)", None;
    Dos860 => "DOS (IBM860)", None;
    Dos863 => "DOS (IBM863)", None;
    Windows1252 => "Windows-1252", Some(rs::WINDOWS_1252);
    Ascii => "ASCII", None;
    Windows1251 => "Windows-1251", Some(rs::WINDOWS_1251);
    Dos866 => "DOS (IBM866)", Some(rs::IBM866);
    Koi8R => "KOI8-R", Some(rs::KOI8_R);
    Koi8U => "KOI8-U", Some(rs::KOI8_U);
    MacCyrillic => "Mac OS Cyrillic", Some(rs::X_MAC_CYRILLIC);
    Cyrillic => "ISO-8859-5", Some(rs::ISO_8859_5);
    ShiftJis => "Shift JIS", Some(rs::SHIFT_JIS);
    EucJp => "EUC-JP", Some(rs::EUC_JP);
    EucKr => "EUC-KR", Some(rs::EUC_KR);
    Big5 => "Big5", Some(rs::BIG5);
    Gbk => "GBK", Some(rs::GBK);
    Gb18030 => "GB18030", Some(rs::GB18030);
    Latin2 => "ISO-8859-2", Some(rs::ISO_8859_2);
    Latin4 => "ISO-8859-4", Some(rs::ISO_8859_4);
    Arabic => "ISO-8859-6", Some(rs::ISO_8859_6);
    Greek => "ISO-8859-7", Some(rs::ISO_8859_7);
    Hebrew => "ISO-8859-8", Some(rs::ISO_8859_8);
    Latin6 => "ISO-8859-10", Some(rs::ISO_8859_10);
    Latin7 => "ISO-8859-13", Some(rs::ISO_8859_13);
    Latin8 => "ISO-8859-14", Some(rs::ISO_8859_14);
    Latin10 => "ISO-8859-16", Some(rs::ISO_8859_16);
    Windows874 => "Windows-874", Some(rs::WINDOWS_874);
    Windows1250 => "Windows-1250", Some(rs::WINDOWS_1250);
    Windows1253 => "Windows-1253", Some(rs::WINDOWS_1253);
    Windows1254 => "Windows-1254", Some(rs::WINDOWS_1254);
    Windows1255 => "Windows-1255", Some(rs::WINDOWS_1255);
    Windows1256 => "Windows-1256", Some(rs::WINDOWS_1256);
    Windows1257 => "Windows-1257", Some(rs::WINDOWS_1257);
    Windows1258 => "Windows-1258", Some(rs::WINDOWS_1258);
}

pub(crate) type Menu = BTreeSet<Encoding>;

pub(crate) fn defaults() -> Menu {
    use Encoding::*;
    [
        Utf8,
        MacRoman,
        Latin1,
        Latin9,
        Windows1252,
        Ascii,
        Windows1251,
        Dos866,
        Koi8R,
        Koi8U,
        ShiftJis,
        EucJp,
        Gb18030,
        Big5,
        EucKr,
    ]
    .into()
}

impl Encoding {
    pub(crate) fn choices(self, menu: &Menu) -> impl Iterator<Item = Self> + '_ {
        Self::ALL
            .iter()
            .copied()
            .filter(move |id| *id == self || *id == Self::Utf8 || menu.contains(id))
    }

    // Reject the whole input on an unrepresentable character. HTML numeric
    // references from a lossy encoder could change the meaning of shell input.
    pub(super) fn encode(self, data: Vec<u8>) -> Option<Vec<u8>> {
        use Encoding::*;
        if self == Utf8 {
            return Some(data);
        }
        let text = std::str::from_utf8(&data).ok()?;
        match self {
            Utf16Le => Some(text.encode_utf16().flat_map(u16::to_le_bytes).collect()),
            Utf16Be => Some(text.encode_utf16().flat_map(u16::to_be_bytes).collect()),
            Utf32Le => Some(
                text.chars()
                    .flat_map(|c| (c as u32).to_le_bytes())
                    .collect(),
            ),
            Utf32Be => Some(
                text.chars()
                    .flat_map(|c| (c as u32).to_be_bytes())
                    .collect(),
            ),
            _ if text.is_ascii() => Some(data),
            Latin1 => text.chars().map(|c| u8::try_from(c).ok()).collect(),
            Ascii => None,
            _ if let Some(page) = dos::page(self) => text
                .chars()
                .map(|ch| {
                    if ch.is_ascii() {
                        Some(ch as u8)
                    } else {
                        page.iter()
                            .position(|&entry| entry == ch)
                            .map(|pos| 128 + pos as u8)
                    }
                })
                .collect(),
            _ => {
                let (encoded, _, errors) = self.codec()?.encode(text);
                (!errors).then(|| encoded.into_owned())
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Stream {
    active: Encoding,
    decoder: Option<Decoder>,
    pending: Vec<u8>,
}

impl Stream {
    pub(super) fn decode(&mut self, encoding: Encoding, data: &mut Vec<u8>) {
        use Encoding::*;
        if encoding != self.active {
            self.pending.clear();
            self.active = encoding;
            self.decoder = encoding
                .codec()
                .filter(|_| encoding != Utf8)
                .map(|codec| codec.new_decoder_with_bom_removal());
        }
        let text: String = match encoding {
            Utf8 => return,
            Ascii => data
                .iter()
                .map(|&b| {
                    if b.is_ascii() {
                        char::from(b)
                    } else {
                        char::REPLACEMENT_CHARACTER
                    }
                })
                .collect(),
            _ if let Some(page) = dos::page(encoding) => data
                .iter()
                .map(|&byte| {
                    if byte.is_ascii() {
                        char::from(byte)
                    } else {
                        page[usize::from(byte - 128)]
                    }
                })
                .collect(),
            Latin1 => data.iter().copied().map(char::from).collect(),
            Utf32Be | Utf32Le => {
                self.pending.append(data);
                let (words, tail) = self.pending.as_chunks::<4>();
                let text = words
                    .iter()
                    .map(|&bytes| {
                        let code = if encoding == Utf32Be {
                            u32::from_be_bytes(bytes)
                        } else {
                            u32::from_le_bytes(bytes)
                        };
                        char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
                    })
                    .collect();
                self.pending = tail.to_vec();
                text
            }
            _ => {
                let decoder = self
                    .decoder
                    .as_mut()
                    .expect("encoding with streaming decoder");
                let mut text =
                    String::with_capacity(decoder.max_utf8_buffer_length(data.len()).unwrap());
                let (result, _, _) = decoder.decode_to_string(data, &mut text, false);
                debug_assert_eq!(result, rs::CoderResult::InputEmpty);
                text
            }
        };
        *data = text.into_bytes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streams_preserve_split_sequences_and_control_bytes() {
        for &encoding in Encoding::ALL {
            let word = match encoding {
                Encoding::Windows1251 | Encoding::Dos866 | Encoding::Koi8R => "Привет",
                Encoding::ShiftJis | Encoding::EucJp => "日本",
                Encoding::Utf8
                | Encoding::Utf16Le
                | Encoding::Utf16Be
                | Encoding::Utf32Le
                | Encoding::Utf32Be => "𝄞",
                _ => "test",
            };
            let text = format!("\x1b[31m{word}\x1b[0m\r\n");
            let input = encoding.encode(text.clone().into_bytes()).unwrap();
            let mut stream = Stream::default();
            let mut actual = Vec::new();
            for byte in input {
                let mut part = vec![byte];
                stream.decode(encoding, &mut part);
                actual.extend(part);
            }
            assert_eq!(actual, text.as_bytes(), "{encoding:?}");
        }
        assert_eq!(
            Encoding::Windows1251.encode("Я".as_bytes().to_vec()),
            Some(vec![0xdf])
        );
        assert!(
            Encoding::Windows1251
                .encode("echo 界".as_bytes().to_vec())
                .is_none()
        );
        assert_eq!(
            Encoding::Utf8.choices(&Menu::new()).collect::<Vec<_>>(),
            [Encoding::Utf8]
        );
    }
}
