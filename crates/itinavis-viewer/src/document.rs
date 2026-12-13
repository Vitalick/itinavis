//! Read-only document models. All paths refer to keys inside a document.
use serde::{Deserialize, Serialize};
use std::path::Path;

mod parse;
#[cfg(test)]
mod tests;

pub const MAX_BYTES: usize = 256 * 1024;
const MAX_ROWS: usize = 8192;
const MAX_DEPTH: usize = 48;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Markdown,
    Json,
    Toml,
    Yaml,
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Source,
    #[default]
    Formatted,
    Both,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rule {
    pub kind: Kind,
    pub enabled: bool,
    pub patterns: String,
    pub mode: Mode,
    #[serde(default)]
    pub scope: Scope,
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    All,
    Local,
    Remote,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Json => "JSON",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
        }
    }
    pub fn sample(self) -> &'static str {
        match self {
            Self::Markdown => "# Itinavis\n\n- [x] Markdown\n- [ ] PDF",
            Self::Json => r#"{"project": "Itinavis", "files": ["a", "b"]}"#,
            Self::Toml => "[project]\nname = 'Itinavis'\nfiles = ['a', 'b']",
            Self::Yaml => "project: Itinavis\nfiles:\n  - a\n  - b",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub formats: Vec<Rule>,
    pub external: bool,
    pub remember: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            formats: [
                (Kind::Markdown, "md, markdown, mdown, mkd, README"),
                (Kind::Json, "json, geojson, ipynb"),
                (Kind::Toml, "toml"),
                (Kind::Yaml, "yaml, yml"),
            ]
            .map(|(kind, pat)| Rule {
                kind,
                enabled: true,
                patterns: pat.to_owned(),
                mode: Mode::Formatted,
                scope: Scope::All,
            })
            .into(),
            external: true,
            remember: false,
        }
    }
}
impl Rules {
    /// Match concrete names/extensions before a wildcard, preserving priority within each group.
    pub fn choose(&self, path: &Path, remote: bool) -> Option<&Rule> {
        let name = path.file_name()?.to_str()?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let mut fallback = None;
        for r in &self.formats {
            if !r.enabled
                || matches!(
                    (r.scope, remote),
                    (Scope::Remote, false) | (Scope::Local, true)
                )
            {
                continue;
            }
            for token in r
                .patterns
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if token == "*" {
                    fallback.get_or_insert(r);
                } else if token.eq_ignore_ascii_case(name)
                    || (!ext.is_empty()
                        && token
                            .trim_start_matches("*.")
                            .trim_start_matches('.')
                            .eq_ignore_ascii_case(ext))
                {
                    return Some(r);
                }
            }
        }
        fallback
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub enum Style {
    #[default]
    Value,
    Group,
    Heading(u8),
    Quote,
    Code,
    Table,
    Paragraph,
}

#[derive(Debug, Default)]
pub struct Row {
    pub title: String,
    pub text: String,
    pub path: String,
    pub line: usize,
    pub end_line: Option<usize>,
    pub depth: usize,
    pub children: usize,
    pub style: Style,
    pub links: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Document {
    pub title: String,
    pub rows: Vec<Row>,
}
impl Document {
    pub fn parse(kind: Kind, src: &str) -> Result<Self, String> {
        if src.len() > MAX_BYTES {
            return Err("limit".into());
        }
        let mut doc = Self {
            title: kind.name().to_owned(),
            rows: Vec::new(),
        };
        parse::build(&mut doc, kind, src)?;
        Ok(doc)
    }
    fn push(&mut self, row: Row) -> Result<usize, String> {
        if self.rows.len() >= MAX_ROWS || row.depth > MAX_DEPTH || row.path.len() > 2048 {
            return Err("limit".into());
        }
        let index = self.rows.len();
        self.rows.push(row);
        Ok(index)
    }
    pub fn matching(
        &self,
        query: &str,
        collapsed: &std::collections::BTreeSet<usize>,
    ) -> Vec<usize> {
        let query = query.to_lowercase();
        let mut result = Vec::new();
        let mut skip = None;
        for (i, row) in self.rows.iter().enumerate() {
            if query.is_empty() {
                if skip.is_some_and(|depth| depth < row.depth) {
                    continue;
                }
                skip = collapsed.contains(&i).then_some(row.depth);
            } else if !row.title.to_lowercase().contains(&query)
                && !row.text.to_lowercase().contains(&query)
                && !row.path.to_lowercase().contains(&query)
            {
                continue;
            }
            result.push(i);
        }
        result
    }
}
