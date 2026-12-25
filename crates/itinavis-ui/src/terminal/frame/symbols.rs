//! Resolve whole VT cells, keeping the terminal font for the surrounding text.
use super::*;
use std::collections::HashMap;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Icon,
    Emoji,
    Symbol,
}

impl Kind {
    fn of(cell: &str) -> Option<Self> {
        match cell.chars().next()? {
            '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}' => {
                Some(Self::Icon)
            }
            '\u{1f000}'..='\u{1faff}' => Some(Self::Emoji),
            _ if cell.contains('\u{fe0f}') => Some(Self::Emoji),
            '\u{2190}'..='\u{21ff}'
            | '\u{2300}'..='\u{23ff}'
            | '\u{25a0}'..='\u{27ff}'
            | '\u{2900}'..='\u{297f}'
            | '\u{2b00}'..='\u{2bff}' => Some(Self::Symbol),
            _ => None,
        }
    }

    fn priority(self, family: &str) -> Option<u8> {
        // Private-use codes are not interchangeable. An unrelated UI
        // icon font can have a perfectly valid but wrong glyph at U+E0A0.
        match self {
            Self::Icon if family.contains("nerd font mono") => Some(0),
            Self::Icon
                if family.contains("nerd")
                    || family.contains("powerline")
                    || family.ends_with(" nf")
                    || family.ends_with(" nfm") =>
            {
                Some(1)
            }
            Self::Icon
                if family.contains("awesome")
                    || family.contains("devicons")
                    || family.contains("octicons")
                    || family.contains("cascadia") =>
            {
                Some(2)
            }
            Self::Emoji if family.contains("emoji") => Some(u8::from(!family.contains("color"))),
            Self::Symbol if family.contains("symbol") => Some(0),
            Self::Symbol if family.contains("dejavu") || family.contains("unicode") => Some(1),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Choice {
    Original,
    Installed(Font),
    Draw(char),
}

#[derive(Default)]
pub(super) struct Fallbacks {
    installed: Option<Vec<(String, String)>>,
    choices: HashMap<Font, HashMap<String, Choice>>,
}

impl Fallbacks {
    fn choose(
        &mut self,
        cell: &str,
        kind: Kind,
        primary: &Font,
        size: Pixels,
        win: &Window,
    ) -> Choice {
        let cached = self.choices.entry(primary.clone()).or_default();
        if let Some(choice) = cached.get(cell) {
            return choice.clone();
        }
        let system = win.text_system();
        let text: SharedString = cell.to_owned().into();
        let supports = |font: &Font| {
            let run = TextRun {
                font: font.clone(),
                len: cell.len(),
                ..Default::default()
            };
            let line = system.shape_line(text.clone(), size, &[run], None);
            // DirectWrite can give .notdef a valid advance. Check the actual
            // shaped glyphs, not just the requested family or its metrics.
            let id = system.resolve_font(font);
            !line.runs.is_empty()
                && line.runs.iter().all(|run| {
                    !run.glyphs.is_empty()
                        && run.glyphs.iter().all(|g| {
                            g.id != GlyphId(0)
                                && (run.font_id == id || kind == Kind::Emoji && g.is_emoji)
                        })
                })
        };
        let choice = if supports(primary) {
            Choice::Original
        } else {
            let installed = self.installed.get_or_insert_with(|| {
                system
                    .all_font_names()
                    .into_iter()
                    .map(|name| (name.to_lowercase(), name))
                    .collect()
            });
            let mut candidates: Vec<_> = installed
                .iter()
                .filter_map(|(lower, name)| Some((kind.priority(lower)?, name)))
                .collect();
            candidates.sort_unstable();
            let fallback = candidates
                .into_iter()
                .map(|(_, name)| font(name.clone()))
                .find(supports);
            if let Some(fallback) = fallback {
                Choice::Installed(fallback)
            } else if matches!(
                cell,
                "\u{e0a0}" | "\u{e0b0}" | "\u{e0b1}" | "\u{e0b2}" | "\u{e0b3}"
            ) {
                Choice::Draw(cell.chars().next().unwrap())
            } else {
                // Retain the platform shaper's normal script fallback.
                Choice::Original
            }
        };
        if cached.len() >= 1024 {
            cached.clear();
        }
        cached.insert(cell.to_owned(), choice.clone());
        choice
    }
}

#[derive(Default)]
pub(super) struct Row {
    text: String,
    offset: usize,
    runs: Vec<TextRun>,
    pub(super) icons: Vec<Powerline>,
}

impl Row {
    pub(super) fn reset(&mut self, line: &str) {
        self.text = line.to_owned();
        self.offset = 0;
        self.runs.clear();
        self.icons.clear();
    }

    pub(super) fn push(&mut self, run: TextRun, columns: &[u16], faces: &Faces, win: &Window) {
        self.push_with(run, columns, |cell, kind, font| {
            faces
                .symbols
                .borrow_mut()
                .choose(cell, kind, font, faces.size, win)
        });
    }

    fn push_with(
        &mut self,
        run: TextRun,
        columns: &[u16],
        mut choose: impl FnMut(&str, Kind, &Font) -> Choice,
    ) {
        let mut start = self.offset;
        self.offset += run.len;
        let mut byte = start;
        while !columns.is_empty() && byte < self.offset {
            let mut end = byte + 1;
            while end < self.offset && columns[end] == columns[byte] {
                end += 1;
            }
            let cell = &self.text[byte..end];
            if let Some(kind) = Kind::of(cell) {
                match choose(cell, kind, &run.font) {
                    Choice::Original => {}
                    Choice::Installed(font) => {
                        if start < byte {
                            self.runs.push(TextRun {
                                len: byte - start,
                                ..run.clone()
                            });
                        }
                        self.runs.push(TextRun {
                            len: end - byte,
                            font,
                            ..run.clone()
                        });
                        start = end;
                    }
                    Choice::Draw(symbol) => {
                        // Figure space keeps byte indices, backgrounds and the
                        // VT map intact. The original screen is never modified.
                        self.text.replace_range(byte..end, "\u{2007}");
                        self.icons.push(Powerline {
                            byte,
                            symbol,
                            color: packed(run.color),
                        });
                    }
                }
            }
            byte = end;
        }
        if start < self.offset {
            self.runs.push(TextRun {
                len: self.offset - start,
                ..run
            });
        }
    }

    pub(super) fn shape(&mut self, size: Pixels, win: &Window) -> ShapedLine {
        win.text_system().shape_line(
            std::mem::take(&mut self.text).into(),
            size,
            &self.runs,
            None,
        )
    }
}
