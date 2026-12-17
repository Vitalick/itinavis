//! Search predicates use listing metadata first, then explicitly selected
//! local content providers. Only serializable identifiers go into presets.
use super::*;
use crate::columns::content as wdx;
use itinavis_plugins::Addon;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

mod editor;
pub(crate) mod fields;
#[cfg(test)]
mod tests;

pub(super) use editor::Editor;
pub(super) use wdx::BATCH;

const BUILTIN: &str = "itinavis";
const MAX_RULES: usize = wdx::MAX_COLUMNS - 1; // Reserve one field for duplicate grouping.

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Spec {
    enabled: bool,
    any: bool,
    rules: Vec<Rule>,
    duplicate: Field,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Rule {
    field: Field,
    op: Op,
    value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Field {
    provider: String,
    name: String,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            provider: BUILTIN.into(),
            name: "full_name".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Op {
    #[default]
    Contains,
    NotContains,
    ContainsCase,
    NotContainsCase,
    Equal,
    NotEqual,
    EqualCase,
    NotEqualCase,
    Regex,
    NotRegex,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

enum Test {
    Text(Regex, bool),
    Number(Op, i128),
    Pair(String, bool),
}

impl Test {
    fn pair(op: Op, value: &str) -> Result<Self, &'static str> {
        let value = value.trim();
        let extension = value.strip_prefix('.').unwrap_or(value);
        if !matches!(op, Op::Equal | Op::NotEqual)
            || extension.len() > 255
            || extension.split('.').any(str::is_empty)
            || !extension
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+'))
        {
            return Err("search.plugin.error.bad_extension");
        }
        Ok(Self::Pair(extension.to_owned(), op == Op::NotEqual))
    }

    fn compile(op: Op, value: &str) -> Result<Self, &'static str> {
        use Op::*;
        if value.len() > 4096 {
            return Err("search.error.too_long");
        }
        if matches!(op, Less | LessEqual | Greater | GreaterEqual) {
            return Ok(Self::Number(
                op,
                value
                    .trim()
                    .parse()
                    .map_err(|_| "search.plugin.error.bad_number")?,
            ));
        }
        let equal = matches!(op, Equal | EqualCase | NotEqual | NotEqualCase);
        if !equal && value.is_empty() {
            return Err("search.plugin.error.empty");
        }
        let pattern = match op {
            Regex | NotRegex => value.to_owned(),
            _ if equal => format!(r"\A{}\z", regex::escape(value)),
            _ => regex::escape(value),
        };
        let case = matches!(
            op,
            ContainsCase | NotContainsCase | EqualCase | NotEqualCase | Regex | NotRegex
        );
        let negate = matches!(
            op,
            NotContains | NotContainsCase | NotEqual | NotEqualCase | NotRegex
        );
        let re = RegexBuilder::new(&pattern)
            .case_insensitive(!case)
            .size_limit(1024 * 1024)
            .build()
            .map_err(|_| "search.plugin.error.bad_regex")?;
        Ok(Self::Text(re, negate))
    }

    fn accepts(&self, value: Option<&str>) -> bool {
        // An unavailable value is not evidence that a negative predicate holds.
        let Some(value) = value else { return false };
        match self {
            Self::Text(re, negate) => re.is_match(value) != *negate,
            Self::Pair(extension, negate) => {
                fields::paired(value, extension).is_some_and(|present| present != *negate)
            }
            Self::Number(op, n) => value.trim().parse::<i128>().is_ok_and(|v| match op {
                Op::Less => v < *n,
                Op::LessEqual => v <= *n,
                Op::Greater => v > *n,
                Op::GreaterEqual => v >= *n,
                _ => false,
            }),
        }
    }
}

#[derive(Default)]
pub(super) struct Filter {
    unix_paths: bool,
    any: bool,
    builtins: Vec<(String, Test)>,
    duplicate: Option<String>,
    providers: Vec<Provider>,
}

struct Provider {
    addon: &'static Addon,
    fields: Vec<String>,
    tests: Vec<(usize, Test)>,
    duplicate: Option<usize>,
}

pub(super) struct Evaluation {
    pub accepted: bool,
    pub group: Option<String>,
}

impl Spec {
    pub(super) fn compile(self, local: bool, duplicate: bool) -> Result<Filter, &'static str> {
        let mut filter = Filter::default();
        if self.enabled {
            if self.rules.is_empty() || self.rules.len() > MAX_RULES {
                return Err("search.plugin.error.invalid");
            }
            filter.any = self.any;
            for Rule { field, op, value } in self.rules {
                let test = if field.provider == BUILTIN && field.name == "paired_extension" {
                    Test::pair(op, &value)?
                } else {
                    Test::compile(op, &value)?
                };
                filter.add(field, Some(test), local)?;
            }
        }
        if duplicate {
            filter.add(self.duplicate, None, local)?;
        }
        Ok(filter)
    }
}

impl Filter {
    pub(super) fn set_unix_paths(&mut self, unix: bool) {
        self.unix_paths = unix;
    }

    pub(super) fn inventory_sufficient(&self, posix: bool) -> bool {
        // Older providers cannot supply POSIX ownership and mode bits.
        self.builtins
            .iter()
            .map(|(name, _)| name)
            .chain(self.duplicate.iter())
            .all(|name| {
                matches!(
                    name.as_str(),
                    "full_name"
                        | "name"
                        | "extension"
                        | "path"
                        | "full_path"
                        | "length"
                        | "size"
                        | "modified"
                        | "modified_time"
                        | "hidden"
                        | "folder"
                        | "system"
                ) || posix
                    && matches!(
                        name.as_str(),
                        "permissions" | "owner" | "group" | "readonly"
                    )
            })
    }

    fn value(&self, item: &Entry, key: &str) -> Option<String> {
        let value = fields::value(item, key)?;
        Some(if self.unix_paths && matches!(key, "path" | "full_path") {
            value.replace('\\', "/")
        } else {
            value
        })
    }

    fn add(&mut self, field: Field, test: Option<Test>, local: bool) -> Result<(), &'static str> {
        if field.provider == BUILTIN {
            if field.name == "paired_extension" && test.is_none() {
                return Err("search.plugin.error.invalid");
            }
            if !fields::available(local).any(|(key, _)| key == field.name) {
                return Err("search.plugin.error.missing");
            }
            if let Some(test) = test {
                self.builtins.push((field.name, test));
            } else {
                self.duplicate = Some(field.name);
            }
            return Ok(());
        }
        if !local {
            return Err("search.plugin.error.local");
        }
        if field.name.is_empty() {
            return Err("search.plugin.error.invalid");
        }
        let addon = wdx::providers()
            .find(|a| a.id == field.provider)
            .ok_or("search.plugin.error.missing")?;
        let p = match self.providers.iter_mut().find(|p| p.addon.id == addon.id) {
            Some(p) => p,
            None => self.providers.push_mut(Provider {
                addon,
                fields: Vec::new(),
                tests: Vec::new(),
                duplicate: None,
            }),
        };
        let index = p
            .fields
            .iter()
            .position(|key| *key == field.name)
            .unwrap_or_else(|| {
                p.fields.push(field.name);
                p.fields.len() - 1
            });
        if let Some(test) = test {
            p.tests.push((index, test));
        } else {
            p.duplicate = Some(index);
        }
        Ok(())
    }

    pub(super) fn external(&self) -> bool {
        !self.providers.is_empty()
    }

    pub(super) fn validate(&self, scan: &Scan) -> io::Result<()> {
        for p in &self.providers {
            if scan.is_cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let available = wdx::field_names(p.addon)?;
            if p.fields.iter().any(|field| !available.contains(field)) {
                return Err(io::Error::other(format!(
                    "{} · {}",
                    label("search.plugin.error.missing"),
                    p.addon.title
                )));
            }
        }
        Ok(())
    }

    fn builtin_match(&self, entry: &Entry) -> bool {
        self.builtins
            .iter()
            .any(|(name, test)| test.accepts(self.value(entry, name).as_deref()) == self.any)
            == self.any
    }

    pub(super) fn accepts(&self, entry: &Entry) -> bool {
        // Mixed AND/OR evaluation is deferred to the worker's bounded batches.
        self.external() || self.builtin_match(entry)
    }

    pub(super) fn group(&self, entry: &Entry) -> Option<String> {
        self.value(entry, self.duplicate.as_deref()?)
    }

    pub(super) fn evaluate(&self, entries: &[Entry], scan: &Scan) -> io::Result<Vec<Evaluation>> {
        let mut results: Vec<_> = entries
            .iter()
            .map(|e| Evaluation {
                accepted: self.builtin_match(e),
                group: self.group(e),
            })
            .collect();
        for p in &self.providers {
            if scan.is_cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let mut indices = Vec::new();
            for (i, (e, result)) in entries.iter().zip(&mut results).enumerate() {
                if result.accepted == self.any && (p.duplicate.is_none() || !result.accepted) {
                    continue;
                }
                if e.kind == Kind::File
                    && e.path.is_absolute()
                    && e.path.to_str().is_some()
                    && p.addon.matches_path(&e.path)
                {
                    indices.push(i);
                } else if !p.tests.is_empty() && !self.any {
                    result.accepted = false;
                }
            }
            if indices.is_empty() {
                continue;
            }
            let fields: Vec<_> = p.fields.iter().map(String::as_str).collect();
            let paths: Vec<_> = indices.iter().map(|i| &entries[*i].path).collect();
            let rows = wdx::read_fields(p.addon, &fields, &paths)?;
            for (i, row) in indices.into_iter().zip(rows) {
                let result = &mut results[i];
                if p.tests
                    .iter()
                    .any(|(col, test)| test.accepts(row[*col].as_deref()) == self.any)
                {
                    result.accepted = self.any;
                }
                if let Some(col) = p.duplicate {
                    result.group.clone_from(&row[col]);
                }
            }
        }
        Ok(results)
    }
}
