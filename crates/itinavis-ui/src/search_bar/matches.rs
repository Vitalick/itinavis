use gpui_kit::SharedString;
use itinavis_viewer_ui::{SearchRegion, search_regions};
use regex::{Regex, RegexBuilder};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

pub(crate) type Span = Range<usize>;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Scope {
    #[default]
    Anywhere,
    Comments,
    Strings,
    ExceptComments,
    ExceptStrings,
    Code,
}

impl Scope {
    pub(super) const ALL: [Self; 6] = [
        Self::Anywhere,
        Self::Comments,
        Self::Strings,
        Self::ExceptComments,
        Self::ExceptStrings,
        Self::Code,
    ];

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Anywhere => "editor.search.anywhere",
            Self::Comments => "editor.search.comments",
            Self::Strings => "editor.search.strings",
            Self::ExceptComments => "editor.search.except_comments",
            Self::ExceptStrings => "editor.search.except_strings",
            Self::Code => "editor.search.code",
        }
    }

    fn accepts(self, hit: &Span, regions: &[(Span, SearchRegion)]) -> bool {
        use SearchRegion::{Comment, String};
        let first = regions.partition_point(|(range, _)| range.end <= hit.start);
        let mut overlaps = regions[first..]
            .iter()
            .take_while(|(r, _)| r.start < hit.end.max(hit.start + 1));
        match self {
            Self::Anywhere => true,
            Self::Comments | Self::Strings => overlaps.any(|(r, kind)| {
                *kind
                    == (if self == Self::Comments {
                        Comment
                    } else {
                        String
                    })
                    && r.start <= hit.start
                    && hit.end <= r.end
            }),
            Self::ExceptComments => !overlaps.any(|(_, k)| *k == Comment),
            Self::ExceptStrings => !overlaps.any(|(_, k)| *k == String),
            Self::Code => overlaps.next().is_none(),
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Query {
    pub text: SharedString,
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_words: bool,
    pub selection_only: bool,
    pub scope: Scope,
}

#[derive(Clone, Default)]
pub(crate) struct Source {
    pub text: SharedString,
    pub language: Option<&'static str>,
    pub selection: Vec<Span>,
}

impl Query {
    fn compile(&self) -> Result<Regex> {
        let pattern = if self.regex {
            self.text.to_string()
        } else {
            regex::escape(&self.text)
        };
        let pattern = if self.whole_words {
            format!(r"\b(?:{pattern})\b")
        } else {
            pattern
        };
        RegexBuilder::new(&pattern)
            .multi_line(true)
            .case_insensitive(!self.case_sensitive)
            .size_limit(1024 * 1024)
            .dfa_size_limit(1024 * 1024)
            .build()
            .map_err(|_| "editor.search.invalid_pattern")
    }

    pub(super) fn find(&self, source: &Source) -> Result<Vec<Span>> {
        if self.text.is_empty() {
            return Ok(Vec::new());
        }
        let re = self.compile()?;
        let regions = if self.scope == Scope::Anywhere {
            Vec::new()
        } else {
            source
                .language
                .and_then(|lang| search_regions(lang, &source.text))
                .ok_or("editor.search.grammar_error")?
        };
        let mut hits = Vec::new();
        let mut scan = |range: Span| {
            let Some(slice) = source.text.get(range.clone()) else {
                return;
            };
            for m in re.find_iter(slice) {
                let hit = range.start + m.start()..range.start + m.end();
                if self.scope.accepts(&hit, &regions) {
                    hits.push(hit);
                }
            }
        };
        if self.selection_only {
            for range in &source.selection {
                scan(range.clone());
            }
        } else {
            scan(0..source.text.len());
        }
        Ok(hits)
    }

    /// Build a single undoable edit from the exact matches being displayed.
    pub(super) fn replace(
        &self,
        source: &Source,
        hits: &[Span],
        value: &str,
        preserve: bool,
    ) -> Result<Change> {
        const LIMIT: &str = "editor.search.replace_limit";
        const MAX: usize = 4 * 1024 * 1024;
        if hits.is_empty() || hits.len() > 100_000 || value.len() > MAX {
            return Err(LIMIT);
        }
        let started = Instant::now();
        let re = (self.regex && value.contains('$'))
            .then(|| self.compile())
            .transpose()?;
        let mut text = String::new();
        let mut previous = 0;
        let mut edits = Vec::with_capacity(hits.len());
        let mut uses_capture = false;
        for hit in hits {
            text.push_str(&source.text[previous..hit.start]);
            let found = &source.text[hit.clone()];
            let mut inserted = value.to_owned();
            if text.len() > MAX {
                return Err(LIMIT);
            }
            if let Some(re) = &re {
                // Preserve anchors and word boundaries from the original search.
                let range = if self.selection_only {
                    source
                        .selection
                        .iter()
                        .find(|r| r.start <= hit.start && r.end >= hit.end)
                        .cloned()
                        .ok_or(LIMIT)?
                } else {
                    0..source.text.len()
                };
                let caps = re
                    .captures_at(&source.text[range.clone()], hit.start - range.start)
                    .ok_or(LIMIT)?;
                if caps.get(0).is_none_or(|m| {
                    m.start() + range.start != hit.start || m.end() + range.start != hit.end
                }) {
                    return Err(LIMIT);
                }
                inserted.clear();
                uses_capture |=
                    expand(&caps, value, &mut inserted, MAX - text.len()).ok_or(LIMIT)?;
            }
            if preserve {
                inserted = preserve_case(found, inserted);
            }
            if text.len() + inserted.len() > MAX || started.elapsed() > Duration::from_secs(3) {
                return Err(LIMIT);
            }
            let start = text.len();
            text.push_str(&inserted);
            if inserted != found {
                edits.push((hit.clone(), start..text.len()));
            }
            previous = hit.end;
        }
        text.push_str(&source.text[previous..]);
        if text.len() > MAX || text.lines().count() > 50_000 {
            return Err(LIMIT);
        }
        Ok(Change {
            text: text.into(),
            edits,
            uses_capture,
        })
    }
}

/// Expand references incrementally so a repeated capture cannot allocate beyond the document limit.
fn expand(
    caps: &regex::Captures<'_>,
    mut value: &str,
    out: &mut String,
    limit: usize,
) -> Option<bool> {
    let mut uses_capture = false;
    while let Some((prefix, rest)) = value.split_once('$') {
        out.push_str(prefix);
        value = rest;
        if let Some(tail) = rest.strip_prefix('$') {
            out.push('$');
            value = tail;
            continue;
        }
        let reference = if let Some(braced) = rest.strip_prefix('{') {
            braced.split_once('}')
        } else {
            let len = rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            (len > 0).then(|| rest.split_at(len))
        };
        let Some((name, tail)) = reference else {
            out.push('$');
            continue;
        };
        value = tail;
        if let Some(m) = name
            .parse::<usize>()
            .map_or_else(|_| caps.name(name), |n| caps.get(n))
        {
            if out.len() + m.len() > limit {
                return None;
            }
            uses_capture = true;
            out.push_str(m.as_str());
        }
    }
    out.push_str(value);
    (out.len() <= limit).then_some(uses_capture)
}

fn preserve_case(found: &str, value: String) -> String {
    let mut letters = found
        .chars()
        .filter(|ch| ch.is_lowercase() || ch.is_uppercase());
    let Some(first) = letters.next() else {
        return value;
    };
    if first.is_uppercase() && letters.clone().all(char::is_uppercase) {
        value.to_uppercase()
    } else if letters.all(char::is_lowercase) {
        let mut result = value.to_lowercase();
        if first.is_uppercase()
            && let Some(ch) = result.chars().next()
        {
            result.replace_range(..ch.len_utf8(), &ch.to_uppercase().to_string());
        }
        result
    } else {
        value
    }
}

pub(crate) struct Change {
    pub(super) uses_capture: bool,
    pub text: SharedString,
    // Byte ranges in the original document and in the replacement result.
    pub edits: Vec<(Span, Span)>,
}

impl Change {
    pub(super) fn replacement(&self, hit: &Span) -> Option<&str> {
        let ix = self
            .edits
            .binary_search_by_key(&hit.start, |(before, _)| before.start)
            .ok()?;
        Some(&self.text[self.edits[ix].1.clone()])
    }

    pub(super) fn map(&self, at: usize, right: bool) -> usize {
        let ix = self
            .edits
            .partition_point(|(range, _)| range.start < at || (right && range.start == at));
        let Some((range, replacement)) = self.edits[..ix].last() else {
            return at;
        };
        if at >= range.end {
            replacement.end + (at - range.end)
        } else if right {
            replacement.end
        } else {
            replacement.start
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiline_unicode_case_word_and_capture_modes() {
        let source = Source {
            text: "猫 Ana\nFox anna Ana\nFOXY".into(),
            ..Default::default()
        };
        let mut query = Query {
            text: "ana\nfox".into(),
            ..Default::default()
        };
        assert_eq!(query.find(&source).unwrap().len(), 2);
        query.whole_words = true;
        let hits = query.find(&source).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0], 4..11);
        assert_eq!(
            query
                .replace(&source, &hits, "$1", false)
                .unwrap()
                .text
                .as_str(),
            "猫 $1 anna Ana\nFOXY"
        );
        query.case_sensitive = true;
        assert!(query.find(&source).unwrap().is_empty());
        query.regex = true;
        query.text = r"(Ana)\n(?P<last>\w+)".into();
        let hits = query.find(&source).unwrap();
        assert_eq!(
            query
                .replace(&source, &hits, "$last $$ ${1}", false)
                .unwrap()
                .text
                .as_str(),
            "猫 Fox $ Ana anna FOXY $ Ana"
        );
        query.text = "[".into();
        assert!(query.find(&source).is_err());
    }
    #[test]
    fn selection_and_language_filters_intersect() {
        let text = "cat\nlet cat = \"cat\"; // cat\ncat";
        let source = Source {
            text: text.into(),
            language: Some("rust"),
            selection: std::iter::once(4..text.len() - 3).collect(),
        };
        for (scope, n) in Scope::ALL.into_iter().zip([3, 1, 1, 2, 2, 1]) {
            let query = Query {
                text: "cat".into(),
                selection_only: true,
                scope,
                ..Default::default()
            };
            let hits = query.find(&source).unwrap();
            assert_eq!(hits.len(), n);
            if scope == Scope::Code {
                let change = query.replace(&source, &hits, "", false).unwrap();
                assert_eq!(change.text.as_str(), "cat\nlet  = \"cat\"; // cat\ncat");
                assert_eq!(change.map(text.len() - 3, true), text.len() - 6);
            }
        }
    }
    #[test]
    fn numbered_groups_and_skipping_a_match_preserve_the_other_text() {
        let source = Source {
            text: "Smith, Ana\nBrown, Dan\nReed, Liv".into(),
            ..Default::default()
        };
        let query = Query {
            text: r"(\w+), (\w+)".into(),
            regex: true,
            ..Default::default()
        };
        let mut hits = query.find(&source).unwrap();
        let skipped = hits.remove(1);
        let change = query.replace(&source, &hits, "$2 $1", false).unwrap();
        assert_eq!(change.replacement(&hits[0]), Some("Ana Smith"));
        assert_eq!(change.replacement(&skipped), None);
        assert_eq!(change.replacement(&hits[1]), Some("Liv Reed"));
        assert_eq!(change.text.as_str(), "Ana Smith\nBrown, Dan\nLiv Reed");
        assert_eq!(change.map(skipped.start, true), skipped.start - 1);
    }
    #[test]
    fn keeps_case_and_limits_expansion() {
        let source = Source {
            text: "ВЕК Век век".into(),
            ..Default::default()
        };
        let query = Query {
            text: "век".into(),
            ..Default::default()
        };
        let hits = query.find(&source).unwrap();
        let change = query.replace(&source, &hits, "век", false).unwrap();
        assert_eq!(change.edits.len(), 2);
        assert_eq!(change.replacement(&hits[2]), None);
        let deleted = query.replace(&source, &hits, "", false).unwrap();
        assert_eq!(deleted.replacement(&hits[1]), Some(""));
        assert_eq!(deleted.map(hits[1].end, true), 1);
        assert_eq!(
            query
                .replace(&source, &hits, "год", true)
                .unwrap()
                .text
                .as_str(),
            "ГОД Год год"
        );
        assert!(
            query
                .replace(&source, &hits, &"q".repeat(1 << 21), false)
                .is_err()
        );
    }
}
