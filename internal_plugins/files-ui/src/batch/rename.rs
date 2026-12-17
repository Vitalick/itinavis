//! Expand rename masks without modifying the source or interpreting a result as a path.
use super::LIMIT;
use crate::search::plugins::fields::local_date;
use itinavis_files::{Entry, Kind};
use std::{collections::BTreeSet, fmt::Write, path::Path};

const BAD_MASK: &str = "batch.error.bad_mask";
const BAD_NAME: &str = "batch.error.bad_name";
const NO_VALUE: &str = "batch.error.no_value";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(super) struct Masks {
    pub(super) name: String,
    pub(super) extension: String,
    pub(super) start: i64,
    pub(super) step: i64,
    pub(super) digits: usize,
    pub(super) case: usize,
    pub(super) include_extension: bool,
}

impl Default for Masks {
    fn default() -> Self {
        Self {
            name: "[N]".into(),
            extension: "[E]".into(),
            start: 1,
            step: 1,
            digits: 1,
            case: 0,
            include_extension: true,
        }
    }
}

impl Masks {
    /// Gather provider keys once per batch. Escaped brackets cannot request a field.
    pub(super) fn fields(&self) -> Result<BTreeSet<&str>, &'static str> {
        let mut keys = BTreeSet::new();
        for mut mask in [self.name.as_str(), self.extension.as_str()] {
            while let Some((_, token)) = next_token(&mut mask)? {
                if let Some(spec) = token.strip_prefix('=') {
                    let (key, range) = field_parts(spec)?;
                    select("", range)?;
                    keys.insert(key);
                }
            }
        }
        Ok(keys)
    }

    /// Expand both masks against the original entry, replace once, then apply final casing.
    /// The caller checks the resulting component against the destination provider's rules.
    pub(super) fn transform(
        &self,
        item: &Entry,
        index: usize,
        replace: impl FnOnce(&str) -> Result<String, &'static str>,
        field: impl Fn(&str) -> Option<String>,
    ) -> Result<String, &'static str> {
        item.path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(BAD_NAME)?;
        let mut name = self.expand(&self.name, item, index, &field)?;
        let mut result = if item.kind == Kind::Folder {
            replace(&name)?
        } else {
            let ext = self.expand(&self.extension, item, index, &field)?;
            let append = |name: &mut String| {
                if !ext.is_empty() || (self.extension == "[E]" && item.path.extension().is_some()) {
                    name.push('.');
                    name.push_str(&ext);
                }
            };
            if self.include_extension {
                append(&mut name);
                replace(&name)?
            } else {
                let mut replaced = replace(&name)?;
                append(&mut replaced);
                replaced
            }
        };
        apply_case(&mut result, 0, self.case)?;
        if result.len() > LIMIT {
            return Err("batch.error.too_long");
        }
        if result.contains(['/', '\\', '\0'])
            || Path::new(&result).file_name() != Some(result.as_ref())
        {
            return Err(BAD_NAME);
        }
        Ok(result)
    }

    fn expand(
        &self,
        mut mask: &str,
        item: &Entry,
        index: usize,
        field: &dyn Fn(&str) -> Option<String>,
    ) -> Result<String, &'static str> {
        let mut out = String::new();
        let (mut offset, mut case) = (0, 0);
        while let Some((literal, key)) = next_token(&mut mask)? {
            out.push_str(literal);
            match key {
                "[" | "]" => out.push_str(key),
                // Folder names always include their dot suffix.
                "!" | "I" => {}
                "U" | "L" | "F" | "f" | "n" => {
                    apply_case(&mut out, offset, case)?;
                    offset = out.len();
                    case = match key {
                        "U" => 2,
                        "L" => 1,
                        "F" => 4,
                        "f" => 5,
                        _ => 0,
                    };
                }
                "C" => {
                    // Bound user-controlled padding, including values from saved presets.
                    if !(1..=19).contains(&self.digits) {
                        return Err(BAD_MASK);
                    }
                    let index = i128::try_from(index).map_err(|_| BAD_MASK)?;
                    let n = i128::from(self.start) + i128::from(self.step) * index;
                    let n = i64::try_from(n).map_err(|_| BAD_MASK)?;
                    let width = self.digits + usize::from(n < 0);
                    write!(out, "{n:0width$}").map_err(|_| BAD_MASK)?;
                }
                "S" => write!(out, "{}", item.size.ok_or(NO_VALUE)?).map_err(|_| BAD_MASK)?,
                "%USERNAME%" => {
                    let username = ["USERNAME", "USER"]
                        .into_iter()
                        .find_map(|k| std::env::var(k).ok().filter(|s| !s.trim().is_empty()))
                        .ok_or(NO_VALUE)?;
                    out.push_str(&username);
                }
                _ if let Some(spec) = key.strip_prefix('=') => {
                    let (key, range) = field_parts(spec)?;
                    let value = field(key).filter(|s| !s.is_empty()).ok_or(NO_VALUE)?;
                    out.push_str(select(&value, range)?);
                }
                _ if let Some(format) = date_format(key) => {
                    let date = item
                        .metadata
                        .modified
                        .and_then(local_date)
                        .ok_or(NO_VALUE)?;
                    write!(out, "{}", date.format(format)).map_err(|_| NO_VALUE)?;
                }
                _ => out.push_str(path_field(item, key)?),
            }
            if out.len() > LIMIT {
                return Err("batch.error.too_long");
            }
        }
        out.push_str(mask);
        apply_case(&mut out, offset, case)?;
        if out.len() > LIMIT {
            return Err("batch.error.too_long");
        }
        Ok(out)
    }
}

fn next_token<'a>(mask: &mut &'a str) -> Result<Option<(&'a str, &'a str)>, &'static str> {
    let Some(i) = mask.find(['[', ']']) else {
        return Ok(None);
    };
    let (text, rest) = mask.split_at(i);
    let rest = rest.strip_prefix('[').ok_or(BAD_MASK)?;
    let (token, tail) = if let Some(tail) = rest.strip_prefix("]]") {
        ("]", tail)
    } else {
        rest.split_once(']').ok_or(BAD_MASK)?
    };
    *mask = tail;
    Ok(Some((text, token)))
}

fn field_parts(spec: &str) -> Result<(&str, &str), &'static str> {
    let (key, range) = spec.split_once(':').unwrap_or((spec, ""));
    if key.trim().is_empty() || key.contains('[') || spec.ends_with(':') {
        return Err(BAD_MASK);
    }
    Ok((key.trim(), range))
}

fn date_format(token: &str) -> Option<&'static str> {
    Some(match token {
        "d" => "%Y-%m-%d",
        "t" => "%H-%M-%S",
        "YMD" => "%Y%m%d",
        "hms" => "%H%M%S",
        "Y" => "%Y",
        "M" => "%m",
        "D" => "%d",
        "h" => "%H",
        "m" => "%M",
        "s" => "%S",
        _ => return None,
    })
}

fn path_field<'a>(item: &'a Entry, key: &str) -> Result<&'a str, &'static str> {
    let path = &item.path;
    let (tag, range) = key.split_at_checked(1).ok_or(BAD_MASK)?;
    let part = match tag {
        "N" if item.kind != Kind::Folder => path.file_stem(),
        "N" | "A" => path.file_name(),
        "E" if item.kind == Kind::Folder => None,
        "E" => path.extension(),
        "P" => path.parent().and_then(Path::file_name),
        "G" => path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name),
        _ => return select(path.to_str().ok_or(BAD_NAME)?, key),
    };
    select(part.unwrap_or_default().to_str().ok_or(BAD_NAME)?, range)
}

/// Positions are one-based, inclusive, and count Unicode characters from either end.
fn select<'a>(text: &'a str, range: &str) -> Result<&'a str, &'static str> {
    if range.is_empty() {
        return Ok(text);
    }
    let position = |value: &str| match value.parse::<isize>() {
        Err(_) | Ok(0) => Err(BAD_MASK),
        Ok(i) if i < 0 => Ok(text.chars().count().saturating_sub(i.unsigned_abs())),
        Ok(i) => Ok(i.unsigned_abs() - 1),
    };
    let suffix = range
        .strip_prefix('-')
        .unwrap_or(range)
        .trim_start_matches(|c: char| c.is_ascii_digit());
    let start = position(&range[..range.len() - suffix.len()])?;
    let count = if suffix.is_empty() {
        1
    } else if suffix == "-" {
        usize::MAX
    } else if let Some(end) = suffix.strip_prefix('-') {
        (position(end)? + 1).saturating_sub(start)
    } else if let Some(size) = suffix.strip_prefix(',') {
        size.parse::<std::num::NonZeroUsize>()
            .map_err(|_| BAD_MASK)?
            .get()
    } else {
        return Err(BAD_MASK);
    };
    let byte = |i| text.char_indices().nth(i).map_or(text.len(), |(b, _)| b);
    Ok(&text[byte(start)..byte(start.saturating_add(count))])
}

fn apply_case(text: &mut String, offset: usize, case: usize) -> Result<(), &'static str> {
    let source = &text[offset..];
    let changed = match case {
        0 => return Ok(()),
        1 => source.to_lowercase(),
        2 => source.to_uppercase(),
        3..=5 => {
            let lower = source.to_lowercase();
            let mut out = String::with_capacity(lower.len());
            let mut first = true;
            for part in lower.split_inclusive(|c: char| !c.is_alphanumeric()) {
                let word = part.trim_end_matches(|c: char| !c.is_alphanumeric());
                if word.is_empty() || (!first && (case == 3 || (case == 5 && connector(word)))) {
                    out.push_str(part);
                    continue;
                }
                first = false;
                let mut chars = part.chars();
                if let Some(c) = chars.next() {
                    out.extend(c.to_uppercase());
                    out.push_str(chars.as_str());
                }
            }
            out
        }
        _ => return Err(BAD_MASK),
    };
    text.replace_range(offset.., &changed);
    Ok(())
}

fn connector(word: &str) -> bool {
    const WORDS: &[&str] = &[
        "a", "an", "and", "as", "at", "but", "by", "for", "in", "of", "on", "or", "the", "to",
        "with", "а", "без", "в", "во", "для", "до", "за", "и", "из", "или", "к", "ко", "на", "над",
        "но", "о", "об", "от", "по", "под", "при", "с", "со", "у",
    ];
    WORDS.contains(&word)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn file(path: &str) -> Entry {
        Entry::posix(path.into(), Kind::File, Some(123))
    }

    fn expand(item: &Entry, name: &str) -> Result<String, &'static str> {
        Masks {
            name: name.into(),
            extension: String::new(),
            ..Masks::default()
        }
        .transform(item, 0, |s| Ok(s.into()), |_| None)
    }

    #[test]
    fn limits_expansion_even_without_a_search_pattern() {
        let item = file("photo-0123456789.jpg");
        for mask in ["x".repeat(LIMIT + 1), "[N]".repeat(300)] {
            assert_eq!(expand(&item, &mask), Err("batch.error.too_long"));
        }
    }

    #[test]
    fn defaults_keep_extensionless_files_dotfiles_and_dotted_directories() {
        for name in [
            "README",
            ".env",
            ".config.toml",
            "archive.tar.gz",
            "name.",
            "[N].txt",
        ] {
            assert_eq!(
                Masks::default()
                    .transform(&file(name), 0, |s| Ok(s.into()), |_| None)
                    .as_deref(),
                Ok(name)
            );
        }
        let folder = Entry::posix("foo.bar".into(), Kind::Folder, None);
        let masks = Masks {
            name: "[!][N][E]".into(),
            extension: "zip".into(),
            include_extension: false,
            ..Masks::default()
        };
        assert_eq!(
            masks
                .transform(&folder, 0, |s| Ok(s.replace("bar", "baz")), |_| None)
                .as_deref(),
            Ok("foo.baz")
        );
    }

    #[test]
    fn ranges_count_unicode_chars_in_each_path_component() {
        let item = file("top/set/Сл🦀во.TXT");
        let mask = "[1-3]_[G]_[P]_[N1-3]_[N2,3]_[N-3-]_[N-2--1]_[E1]_[A]";
        assert_eq!(
            expand(&item, mask).as_deref(),
            Ok("top_top_set_Сл🦀_л🦀в_🦀во_во_T_Сл🦀во.TXT")
        );
        assert_eq!(expand(&item, "[N99-]x[N-999-]").as_deref(), Ok("xСл🦀во"));
    }

    #[test]
    fn counter_uses_zero_based_row_and_rejects_overflow() {
        let item = file("a.txt");
        let mut masks = Masks {
            name: "[C]_[C]".into(),
            start: 5,
            step: -2,
            digits: 3,
            ..Masks::default()
        };
        let run = |m: &Masks, index| m.transform(&item, index, |s| Ok(s.into()), |_| None);
        assert_eq!(run(&masks, 0).as_deref(), Ok("005_005.txt"));
        assert_eq!(run(&masks, 3).as_deref(), Ok("-001_-001.txt"));
        masks.step = i64::MAX;
        assert_eq!(run(&masks, 1), Err(BAD_MASK));
        masks.digits = usize::MAX;
        assert_eq!(run(&masks, 0), Err(BAD_MASK));
    }

    #[test]
    fn replacement_sees_expanded_masks_and_precedes_final_case() {
        let item = file("A.old");
        let mut masks = Masks {
            name: "[N]X".into(),
            extension: "X".into(),
            case: 1,
            ..Masks::default()
        };
        let run = |m: &Masks| m.transform(&item, 0, |s| Ok(s.replace('X', "NEW")), |_| None);
        assert_eq!(run(&masks).as_deref(), Ok("anew.new"));
        masks.include_extension = false;
        assert_eq!(run(&masks).as_deref(), Ok("anew.x"));
        masks.case = 3;
        assert_eq!(run(&masks).as_deref(), Ok("Anew.x"));
    }

    #[test]
    fn case_switches_affect_only_the_following_segment() {
        let item = file("вОйНА и МИР.TxT");
        assert_eq!(
            expand(&item, "[F][N] [f][N]").as_deref(),
            Ok("Война И Мир Война и Мир")
        );
        assert_eq!(
            expand(&item, "[U][N1][L][N2-][n].[E]").as_deref(),
            Ok("Война и мир.TxT")
        );
        assert_eq!(
            expand(&item, "[[]ALPHA[]][f] the LORD of the RINGS").as_deref(),
            Ok("[ALPHA] The Lord of the Rings")
        );
    }

    #[test]
    fn metadata_uses_local_time_and_reports_missing_values() {
        let mut item = file("foo");
        assert_eq!(expand(&item, "[d]"), Err(NO_VALUE));
        item.metadata.modified = Some(UNIX_EPOCH);
        let date = chrono::DateTime::<chrono::Local>::from(UNIX_EPOCH);
        let expected = date
            .format("%Y-%m-%d_%H-%M-%S_%Y%m%d_%H%M%S_%Y%m%d_%H%M%S_123")
            .to_string();
        let mask = "[d]_[t]_[YMD]_[hms]_[Y][M][D]_[h][m][s]_[S]";
        assert_eq!(expand(&item, mask), Ok(expected));
        item.size = None;
        assert_eq!(expand(&item, "[S]"), Err(NO_VALUE));
    }

    #[test]
    fn provider_keys_keep_units_and_ranges_are_applied_to_their_values() {
        let masks = Masks {
            name: "[=wdx.demo.Count.bytes:1-3]-[=wdx.demo.Count.bytes:-2-]".into(),
            extension: "[=wdx.demo.Type]".into(),
            ..Masks::default()
        };
        assert_eq!(
            masks.fields().unwrap(),
            BTreeSet::from(["wdx.demo.Count.bytes", "wdx.demo.Type"])
        );
        let result = masks.transform(
            &file("a"),
            0,
            |s| Ok(s.into()),
            |key| match key {
                "wdx.demo.Count.bytes" => Some("123456".into()),
                "wdx.demo.Type" => Some("text".into()),
                _ => None,
            },
        );
        assert_eq!(result.as_deref(), Ok("123-56.text"));
    }

    #[test]
    fn values_are_literal_and_unsafe_results_never_become_paths() {
        let item = file("foo");
        let masks = Masks {
            name: "[=author]".into(),
            ..Masks::default()
        };
        let run = |s: &str| {
            masks.transform(
                &item,
                0,
                |s| Ok(s.into()),
                |key| (key == "author").then(|| s.into()),
            )
        };
        assert_eq!(run("[C]").as_deref(), Ok("[C]"));
        assert_eq!(run(""), Err(NO_VALUE));
        assert_eq!(expand(&item, "[=not-found]"), Err(NO_VALUE));
        assert_eq!(expand(&item, ""), Err(BAD_NAME));
        for bad in [".", "..", "a/b", r"a\b", "/tmp/file", r"C:\tmp", "a\0b"] {
            assert_eq!(run(bad), Err(BAD_NAME));
        }
        for mask in [
            "[",
            "]",
            "[]",
            "[=]",
            "[unknown]",
            "[N0]",
            "[N1,]",
            "[N1,-2]",
            "[%PATH%]",
        ] {
            assert_eq!(expand(&item, mask), Err(BAD_MASK), "{mask}");
        }
    }
}
