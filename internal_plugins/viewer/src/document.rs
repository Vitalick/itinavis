//! Read-only document models. All paths refer to keys inside a document.
use itinavis_plugins::Plugin;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

mod parse;
mod table;
#[cfg(test)]
mod tests;
pub mod web;

#[path = "../../../sdk/native/document.rs"]
pub mod wire;
pub use table::{Column, Table, TableSort};
pub use wire::{MAX_BYTES, Row, Style};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Markdown,
    Json,
    Toml,
    Yaml,
    Table,
    Web,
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
            Self::Table => Plugin::Table,
            Self::Web => Plugin::Web,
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
            Self::Table => "CSV / TSV / JSONL",
            Self::Web => "JavaScript / CSS",
        }
    }
    pub fn sample(self) -> &'static str {
        match self {
            Self::Markdown => "# Itinavis\n\n- [x] Markdown\n- [ ] PDF",
            Self::Json => r#"{"project": "Itinavis", "files": ["a", "b"]}"#,
            Self::Toml => "[project]\nname = 'Itinavis'\nfiles = ['a', 'b']",
            Self::Yaml => "project: Itinavis\nfiles:\n  - a\n  - b",
            Self::Table => "id,name,size\n1,README.md,1254\n2,main.rs,830\n3,notes.txt,120",
            Self::Web => "function sum(a,b){return a+b;}console.log(sum(1,2));",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub text_font: Option<String>,
    #[serde(default = "default_ligatures")]
    pub ligatures: bool,
    #[serde(deserialize_with = "read_formats")]
    pub formats: Vec<Rule>,
    pub external: bool,
    pub remember: bool,
    /// Choices made while viewing files. Keep these separate from the
    /// configured defaults so disabling memory restores the defaults.
    pub last_modes: BTreeMap<String, Mode>,
    pub download_mib: u16,
    pub size_units: itinavis::sizes::Units,
}

// Profiles written before the table reader have an explicit list of formats.
// Keep their order, disabled rules and custom masks when adding new readers.
fn read_formats<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Rule>, D::Error> {
    let mut formats = Vec::<Rule>::deserialize(d)?;
    for default in Rules::default().formats {
        if !formats.iter().any(|r| r.kind == default.kind) {
            formats.push(default);
        }
    }
    Ok(formats)
}

fn default_ligatures() -> bool {
    true
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            text_font: None,
            ligatures: default_ligatures(),
            formats: [
                (Kind::Markdown, "md, markdown, mdown, mkd, README"),
                (Kind::Json, "json, geojson, ipynb"),
                (Kind::Toml, "toml"),
                (Kind::Yaml, "yaml, yml"),
                (Kind::Table, "csv, tsv, jsonl, ndjson"),
                (Kind::Web, "js, mjs, cjs, jsx, css"),
            ]
            .map(|(kind, pat)| Rule {
                kind,
                enabled: true,
                patterns: pat.to_owned(),
                mode: if kind == Kind::Yaml {
                    Mode::Source
                } else {
                    Mode::Formatted
                },
                scope: Scope::All,
            })
            .into(),
            external: true,
            remember: true,
            last_modes: BTreeMap::new(),
            download_mib: 64,
            size_units: Default::default(),
        }
    }
}
impl Rules {
    /// Store a format identifier only. Never persist a file or server name.
    pub fn mode_key(kind: Option<Kind>, path: &Path) -> Option<String> {
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        Some(match kind {
            Some(Kind::Web) if ext == "css" => "web.css".into(),
            Some(Kind::Web) => "web.js".into(),
            Some(Kind::Table) if ext == "tsv" => "table.tsv".into(),
            Some(Kind::Table) if matches!(ext.as_str(), "jsonl" | "ndjson") => "table.jsonl".into(),
            Some(Kind::Table) => "table.csv".into(),
            Some(kind) => kind.plugin().id().into(),
            None if !ext.is_empty() && ext.len() <= 64 && !ext.contains(char::is_control) => {
                format!("extension.{ext}")
            }
            None => return None,
        })
    }

    pub fn last_mode(&self, key: &str) -> Option<Mode> {
        self.last_modes.get(key).copied().filter(|_| self.remember)
    }

    pub fn record_mode(&mut self, key: &str, mode: Option<Mode>) -> bool {
        if !self.remember || self.last_mode(key) == mode {
            return false;
        }
        if let Some(mode) = mode {
            self.last_modes.insert(key.to_owned(), mode);
        } else {
            self.last_modes.remove(key);
        }
        true
    }

    pub fn set_default_mode(&mut self, index: usize, mode: Mode) {
        let rule = &mut self.formats[index];
        rule.mode = mode;
        let id = rule.kind.plugin().id();
        self.last_modes
            .retain(|key, _| key.split('.').next() != Some(id));
    }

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

#[derive(Debug, Default)]
pub struct Document {
    pub title: String,
    pub rows: Vec<Row>,
    /// Blocks supplied by a prefix-only external SDK viewer cannot be regenerated.
    pub prefix_blocks: bool,
    pub outline: wire::Outline,
    /// Longest line in each inline table column, keyed by its heading row.
    pub grid_widths: std::collections::BTreeMap<usize, Vec<usize>>,
    pub table: Option<Table>,
    pub web: Option<web::Web>,
}
impl Document {
    pub fn parse(kind: Kind, src: &str) -> Result<Self, String> {
        Self::preview(kind, src, "", false)
    }
    pub fn preview(
        kind: Kind,
        src: &str,
        extension: &str,
        truncated: bool,
    ) -> Result<Self, String> {
        if kind == Kind::Table {
            return table::read(src, extension, truncated);
        }
        if kind == Kind::Web {
            return web::read(src, extension, truncated);
        }
        let src = if truncated {
            // Only Markdown can use a partial text document. Never turn a
            // cut heading into a navigation target.
            if kind != Kind::Markdown {
                return Err("limit".into());
            }
            &src[..src.rfind('\n').map_or(0, |i| i + 1)]
        } else {
            src
        };
        parse::read(kind, src)
    }
    pub fn matching(
        &self,
        query: &str,
        collapsed: &std::collections::BTreeSet<usize>,
    ) -> Vec<usize> {
        if let Some(table) = &self.table {
            return table.visible(query, None);
        }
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
