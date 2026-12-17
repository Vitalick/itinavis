//! Text is decoded incrementally, retaining the decoder and enough context
//! for matches that straddle a read. Hex searches always see the original bytes.
use super::query::Encoding;
use super::*;
use encoding_rs::{CoderResult, Decoder};
use regex::bytes;

pub(super) struct Content {
    pub(super) server_literal: Option<String>,
    pattern: bytes::Regex,
    encoding: Option<Encoding>,
    negative: bool,
    overlap: Option<usize>,
    whole_word: bool,
}

impl Encoding {
    fn decoder(self) -> Decoder {
        use encoding_rs::*;
        match self {
            Self::Auto => return UTF_8.new_decoder(), // UTF-8 with UTF-16 BOM detection
            Self::Utf8 => UTF_8,
            Self::Utf16Le => UTF_16LE,
            Self::Utf16Be => UTF_16BE,
            Self::Windows1251 => WINDOWS_1251,
            Self::Dos866 => IBM866,
            Self::Windows1252 => WINDOWS_1252,
            Self::Koi8R => KOI8_R,
        }
        .new_decoder_with_bom_removal()
    }
}

fn hex_pattern(text: &str) -> Result<String, &'static str> {
    let digits: Vec<_> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.is_empty() || !digits.len().is_multiple_of(2) {
        return Err("search.error.bad_hex");
    }
    let mut pattern = String::new();
    for &pair in digits.as_chunks::<2>().0 {
        if pair == ['?', '?'] {
            pattern.push('.');
        } else if pair.iter().all(char::is_ascii_hexdigit) {
            pattern.push_str(r"\x");
            pattern.extend(pair);
        } else {
            return Err("search.error.bad_hex");
        }
    }
    Ok(pattern)
}

fn escaped_text(text: &str) -> String {
    let mut chars = text.chars();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        if c != '\\' {
            value.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => value.push('\n'),
            Some('t') => value.push('\t'),
            Some('r') => value.push('\r'),
            Some('\\') => value.push('\\'),
            Some(c) => {
                value.push('\\');
                value.push(c);
            }
            None => value.push('\\'),
        }
    }
    value
}

impl Content {
    pub(super) fn compile(text: &str, rules: Rules) -> Result<Option<Self>, &'static str> {
        if text.is_empty() {
            return if rules.negative {
                Err("search.error.empty_content")
            } else {
                Ok(None)
            };
        }
        let escaped;
        let literal = if rules.escapes && !rules.hex && !rules.text_regex {
            escaped = escaped_text(text);
            escaped.as_str()
        } else {
            text
        };
        let mut expression = if rules.hex {
            hex_pattern(text)?
        } else if rules.text_regex {
            text.to_owned()
        } else {
            regex::escape(literal)
        };
        let whole_word = rules.whole_word && !rules.hex;
        if whole_word {
            expression = format!(r"\b(?:{expression})\b");
        }
        let pattern = bytes::RegexBuilder::new(&expression)
            .multi_line(true)
            .unicode(!rules.hex)
            .dot_matches_new_line(rules.hex)
            .case_insensitive(!rules.case && !rules.hex)
            .size_limit(4 << 20)
            .build()
            .map_err(|_| "search.error.bad_content")?;
        Ok(Some(Self {
            // A POSIX regular expression, byte pattern or line match would
            // change the meaning of the viewer's Unicode search.
            server_literal: (!rules.text_regex
                && !rules.hex
                && !rules.whole_word
                && matches!(rules.encoding, Encoding::Auto | Encoding::Utf8)
                && !literal.contains(['\n', '\r', '\0', '\u{feff}', '\u{fffd}']))
            .then(|| literal.to_owned()),
            pattern,
            encoding: (!rules.hex).then_some(rules.encoding),
            negative: rules.negative,
            // A case fold can change the number of bytes in a match.
            // Arbitrary regexes have no bounded length and require the complete input.
            overlap: (!rules.text_regex || rules.hex).then_some(text.len() * 4 + 16),
            whole_word,
        }))
    }
}

pub(super) fn contains(mut input: impl Read, text: &Content, scan: &Scan) -> io::Result<bool> {
    let mut decoder = text.encoding.map(Encoding::decoder);
    let mut raw = vec![0; BLOCK];
    let mut decoded = vec![0; if decoder.is_some() { BLOCK * 3 + 16 } else { 0 }];
    let mut window = Vec::new();
    let mut from = 0;
    while !scan.is_cancelled() {
        let n = input.read(&mut raw)?;
        let done = n == 0;
        let block = if let Some(decoder) = &mut decoder {
            let (status, _, written, _) = decoder.decode_to_utf8(&raw[..n], &mut decoded, done);
            if status != CoderResult::InputEmpty {
                return Err(io::ErrorKind::InvalidData.into());
            }
            &decoded[..written]
        } else {
            &raw[..n]
        };
        window.extend_from_slice(block);
        if done {
            return Ok(text.pattern.is_match_at(&window, from) != text.negative);
        }
        if let Some(overlap) = text.overlap {
            if let Some(found) = text.pattern.find_at(&window, from)
                && (!text.whole_word || found.end() < window.len())
            {
                return Ok(!text.negative);
            }
            if window.len() > overlap {
                let start = window.len() - overlap;
                window.copy_within(start.., 0);
                window.truncate(overlap);
                // Ignore a synthetic start-of-word at the retained block edge.
                from = 4;
            }
        } else if window.len() > 64 * 1024 * 1024 {
            // Never report an unread suffix as a successful negative match.
            return Err(io::Error::other(label("search.error.regex_large")));
        }
    }
    Ok(false)
}
