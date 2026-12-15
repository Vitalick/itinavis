//! Read-only document models. All paths refer to keys inside a document.
use itinavis_plugins::Plugin;
use serde::{Deserialize, Serialize};
use std::path::Path;

mod parse;
#[cfg(test)]
mod tests;

#[path = "../../../sdk/native/document.rs"]
pub mod wire;
pub use wire::{MAX_BYTES, Row, Style};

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
    pub fn plugin(self) -> Plugin {
        match self {
            Self::Markdown => Plugin::Markdown,
            Self::Json => Plugin::Json,
            Self::Toml => Plugin::Toml,
            Self::Yaml => Plugin::Yaml,
        }
    }

    pub fn available(self) -> bool {
        itinavis_plugins::enabled(self.plugin())
    }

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
                    // A missing explicit association must not send this file
                    // to a different format's wildcard rule.
                    return r.kind.available().then_some(r);
                }
            }
        }
        fallback.filter(|rule| rule.kind.available())
    }
}

#[derive(Debug)]
pub struct Document {
    pub title: String,
    pub rows: Vec<Row>,
}
impl Document {
    pub fn parse(kind: Kind, src: &str) -> Result<Self, String> {
        parse::read(kind, src)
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
