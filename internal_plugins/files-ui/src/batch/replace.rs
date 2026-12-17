//! Compile a search and its replacement templates once per rename preview.
use regex::{Regex, RegexBuilder};

use super::LIMIT;
const BAD_REPLACEMENT: &str = "batch.error.bad_replacement";

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Search {
    pub(super) find: String,
    pub(super) replacement: String,
    pub(super) case_sensitive: bool,
    pub(super) first: bool,
    pub(super) regex: bool,
    pub(super) substitute: bool,
}

#[derive(Debug, Default)]
pub(super) struct Matcher {
    pattern: Option<Regex>,
    replacements: Vec<Replacement>,
    first: bool,
    substitute: bool,
}

#[derive(Debug)]
struct Replacement {
    // Group zero for regex, or the outer capture of one alternative in a mask.
    group: usize,
    parts: Vec<Part>,
}

#[derive(Debug)]
enum Part {
    Text(String),
    Capture(usize),
}

impl Search {
    pub(super) fn compile(&self) -> Result<Matcher, &'static str> {
        if self.find.is_empty() {
            return Ok(Matcher::default());
        }
        if self.find.len() > LIMIT || self.replacement.len() > LIMIT {
            return Err("batch.error.too_long");
        }
        let compile = |pattern: &str| {
            RegexBuilder::new(pattern)
                .case_insensitive(!self.case_sensitive)
                .dot_matches_new_line(!self.regex)
                .size_limit(1 << 20)
                .build()
                .map_err(|_| "batch.error.bad_regex")
        };
        let (pattern, replacements) = if self.regex {
            let pattern = compile(&self.find)?;
            let template =
                Replacement::parse(&self.replacement, 0, pattern.captures_len() - 1, None)?;
            (pattern, vec![template])
        } else {
            let (pattern, replacements) = self.masks()?;
            (compile(&pattern)?, replacements)
        };
        Ok(Matcher {
            pattern: Some(pattern),
            replacements,
            first: self.first,
            substitute: self.regex && self.substitute,
        })
    }

    // Combine the pairs so that inserted text never becomes input to another pair.
    fn masks(&self) -> Result<(String, Vec<Replacement>), &'static str> {
        let mut pattern = String::new();
        let mut templates = Vec::new();
        let mut values = self.replacement.split('|');
        let mut group = 1;
        for mask in self.find.split('|') {
            if mask.is_empty() {
                return Err(BAD_REPLACEMENT);
            }
            let value = if self.replacement.is_empty() {
                ""
            } else {
                values.next().ok_or(BAD_REPLACEMENT)?
            };
            if !pattern.is_empty() {
                pattern.push('|');
            }
            pattern.push('(');
            pattern.push_str(
                &regex::escape(mask)
                    .replace(r"\*", "(.*)")
                    .replace(r"\?", "(.)"),
            );
            pattern.push(')');
            let count = mask.matches(['*', '?']).count();
            templates.push(Replacement::parse(value, group, count, Some(mask))?);
            group += count + 1;
        }
        if !self.replacement.is_empty() && values.next().is_some() {
            return Err(BAD_REPLACEMENT);
        }
        Ok((pattern, templates))
    }
}

impl Replacement {
    fn parse(
        value: &str,
        group: usize,
        count: usize,
        mask: Option<&str>,
    ) -> Result<Self, &'static str> {
        let mut parts = Vec::new();
        let mut text = String::new();
        let wildcards = mask.unwrap_or_default().matches(['*', '?']).enumerate();
        let mut stars = wildcards.clone().filter(|(_, s)| *s == "*");
        let mut questions = wildcards.filter(|(_, s)| *s == "?");
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            let index = match c {
                '*' if mask.is_some() => stars.next().ok_or(BAD_REPLACEMENT)?.0 + 1,
                '?' if mask.is_some() => questions.next().ok_or(BAD_REPLACEMENT)?.0 + 1,
                '$' if mask.is_none() || count > 0 => match chars.as_str().as_bytes().first() {
                    Some(b'$') => {
                        chars.next();
                        text.push('$');
                        continue;
                    }
                    // A short reference consumes exactly one digit, leaving any suffix intact.
                    Some(d @ b'0'..=b'9') => {
                        chars.next();
                        usize::from(d - b'0')
                    }
                    Some(b'{') => {
                        chars.next();
                        let (digits, suffix) =
                            chars.as_str().split_once('}').ok_or(BAD_REPLACEMENT)?;
                        chars = suffix.chars();
                        digits.parse::<usize>().map_err(|_| BAD_REPLACEMENT)?
                    }
                    _ => {
                        text.push('$');
                        continue;
                    }
                },
                _ => {
                    text.push(c);
                    continue;
                }
            };
            if index > count {
                return Err(BAD_REPLACEMENT);
            }
            if !text.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut text)));
            }
            parts.push(Part::Capture(group + index));
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(Self { group, parts })
    }
}

fn append(output: &mut String, value: &str) -> Result<(), &'static str> {
    if output.len() + value.len() > LIMIT {
        return Err("batch.error.too_long");
    }
    output.push_str(value);
    Ok(())
}

impl Matcher {
    pub(super) fn apply(&self, text: &str) -> Result<String, &'static str> {
        if text.len() > LIMIT {
            return Err("batch.error.too_long");
        }
        let Some(pattern) = &self.pattern else {
            return Ok(text.to_owned());
        };
        let mut output = String::with_capacity(text.len());
        let mut previous = 0;
        for captures in pattern.captures_iter(text) {
            let template = self
                .replacements
                .iter()
                .find(|r| captures.get(r.group).is_some())
                .ok_or(BAD_REPLACEMENT)?;
            let hit = captures.get(0).ok_or(BAD_REPLACEMENT)?;
            if !self.substitute {
                append(&mut output, &text[previous..hit.start()])?;
            }
            for part in &template.parts {
                let value = match part {
                    Part::Text(value) => value.as_str(),
                    Part::Capture(i) => captures.get(*i).map_or("", |m| m.as_str()),
                };
                append(&mut output, value)?;
            }
            if self.substitute {
                return Ok(output);
            }
            previous = hit.end();
            if self.first {
                break;
            }
        }
        append(&mut output, &text[previous..])?;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(find: &str, replacement: &str) -> Search {
        Search {
            find: find.into(),
            replacement: replacement.into(),
            ..Search::default()
        }
    }

    #[test]
    fn blank_search_is_disabled_and_literals_keep_punctuation() {
        let empty = search("", "prefix").compile().unwrap();
        assert_eq!(empty.apply("file"), Ok("file".into()));
        let literal = search("я.+[1]", "$10").compile().unwrap();
        assert_eq!(literal.apply("Я.+[1]я.+[1]"), Ok("$10$10".into()));
        assert_eq!(literal.apply("я1"), Ok("я1".into()));
    }

    #[test]
    fn first_and_case_sensitive_apply_per_name() {
        let matcher = Search {
            case_sensitive: true,
            first: true,
            substitute: true,
            ..search("я", "!")
        }
        .compile()
        .unwrap();
        assert_eq!(matcher.apply("Яяя"), Ok("Я!я".into()));
        assert_eq!(matcher.apply("яя"), Ok("!я".into()));
    }

    #[test]
    fn alternatives_never_rescan_replacement_text() {
        let swap = search("a|b", "b|a").compile().unwrap();
        assert_eq!(swap.apply("abba"), Ok("baab".into()));
        let delete = search("a|b", "").compile().unwrap();
        assert_eq!(delete.apply("abc"), Ok("c".into()));
    }

    #[test]
    fn wildcard_captures_are_local_to_each_alternative() {
        let masks = search("img_?.png|pic_?-*.jpg", "photo_?.png|$2-$1.jpeg")
            .compile()
            .unwrap();
        assert_eq!(masks.apply("IMG_Ж.png"), Ok("photo_Ж.png".into()));
        assert_eq!(masks.apply("Pic_🎨-Лето.JPG"), Ok("Лето-🎨.jpeg".into()));
        let reorder = search("?-*.jpg", "*_?.jpg").compile().unwrap();
        assert_eq!(reorder.apply("9-.jpg"), Ok("_9.jpg".into()));
    }

    #[test]
    fn regex_references_preserve_adjacent_digits_letters_and_dollars() {
        let matcher = Search {
            regex: true,
            ..search(r"(a|b)(\d)", "$2$1word$10_$1$$")
        }
        .compile()
        .unwrap();
        assert_eq!(matcher.apply("A4-b5"), Ok("4AwordA0_A$-5bwordb0_b$".into()));
        let groups = Search {
            regex: true,
            ..search("(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "${10}${1}2")
        }
        .compile()
        .unwrap();
        assert_eq!(groups.apply("abcdefghij"), Ok("ja2".into()));
    }

    #[test]
    fn substitute_extracts_only_the_first_match_and_keeps_non_matches() {
        let matcher = Search {
            regex: true,
            substitute: true,
            ..search(r"(\d+)(x)?", "n$1$2")
        }
        .compile()
        .unwrap();
        assert_eq!(matcher.apply("file_42_88x.txt"), Ok("n42".into()));
        assert_eq!(matcher.apply("readme.txt"), Ok("readme.txt".into()));
    }

    #[test]
    fn malformed_templates_and_patterns_fail_before_the_first_name() {
        for (find, value) in [("a||b", ""), ("a|b", "x"), ("a", "x|y"), ("?", "$2")] {
            assert_eq!(search(find, value).compile().unwrap_err(), BAD_REPLACEMENT);
        }
        let mut regex = Search {
            regex: true,
            ..search("(", "")
        };
        assert_eq!(regex.compile().unwrap_err(), "batch.error.bad_regex");
        regex.find = "(a)".into();
        for value in ["$2", "${1", "${x}", "${20}"] {
            regex.replacement = value.into();
            assert_eq!(regex.compile().unwrap_err(), BAD_REPLACEMENT);
        }
    }

    #[test]
    fn oversized_patterns_and_expansions_fail_cleanly() {
        let query = search(&"a".repeat(LIMIT + 1), "");
        assert_eq!(query.compile().unwrap_err(), "batch.error.too_long");
        let matcher = search("*", "$1$1").compile().unwrap();
        assert_eq!(
            matcher.apply(&"я".repeat(LIMIT / 2)),
            Err("batch.error.too_long")
        );
        let prefix = Search {
            regex: true,
            ..search("^", "_")
        }
        .compile()
        .unwrap();
        assert_eq!(
            prefix.apply(&"a".repeat(LIMIT)),
            Err("batch.error.too_long")
        );
    }
}
