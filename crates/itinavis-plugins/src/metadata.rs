//! Presentation and schema travel with the provider. A missing library has
//! no translations, so the registry falls back to its stable identifier.
use super::{Addon, Entry, Plugin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Translations = BTreeMap<String, String>;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Metadata {
    pub(super) name: Translations,
    pub(super) description: Translations,
    pub(super) kinds: Vec<String>,
    pub(super) settings: Vec<Setting>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub key: String,
    name: Translations,
    #[serde(default)]
    description: Translations,
    pub default: Value,
    #[serde(default)]
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    name: Translations,
}

pub(super) fn local<'a>(map: &'a Translations, lang: &str, fallback: &'a str) -> &'a str {
    let base = lang.split(['-', '_']).next().unwrap_or(lang);
    map.get(lang)
        .or_else(|| map.get(base))
        .or_else(|| map.get("en"))
        .or_else(|| map.values().next())
        .map_or(fallback, String::as_str)
}

fn valid_text(value: &str, limit: usize) -> bool {
    value.len() <= limit && !value.chars().any(char::is_control)
}

pub(super) fn valid_translations(map: &Translations, limit: usize) -> bool {
    map.len() <= 32
        && map.iter().all(|(locale, value)| {
            !locale.is_empty()
                && locale.len() <= 32
                && locale
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                && !value.trim().is_empty()
                && valid_text(value, limit)
        })
}

impl Entry {
    pub fn name(&self, lang: &str) -> &str {
        local(&self.metadata.name, lang, &self.id)
    }
    pub fn description(&self, lang: &str) -> &str {
        local(&self.metadata.description, lang, "")
    }
    pub fn kinds(&self) -> &[String] {
        &self.metadata.kinds
    }
    pub fn settings(&self) -> &[Setting] {
        &self.metadata.settings
    }
}

impl Addon {
    pub fn name(&self, lang: &str) -> &str {
        local(&self.name, lang, &self.title)
    }
    pub fn description(&self, lang: &str) -> &str {
        local(&self.description, lang, "")
    }
    pub(super) fn metadata(&self) -> Metadata {
        let mut name = self.name.clone();
        if name.is_empty() && !self.title.is_empty() {
            name.insert("en".to_owned(), self.title.clone());
        }
        Metadata {
            name,
            description: self.description.clone(),
            kinds: vec![self.kind.clone()],
            settings: self.settings.clone(),
        }
    }
}

impl Choice {
    pub fn name(&self, lang: &str) -> &str {
        local(&self.name, lang, &self.value)
    }
}

impl Setting {
    pub fn name(&self, lang: &str) -> &str {
        local(&self.name, lang, &self.key)
    }
    pub fn description(&self, lang: &str) -> &str {
        local(&self.description, lang, "")
    }

    /// Validate a proposed preference before changing the settings draft.
    pub fn accepts(&self, value: &Value) -> bool {
        match (&self.default, value) {
            (Value::Bool(_), Value::Bool(_)) => self.choices.is_empty(),
            (Value::String(_), Value::String(s)) => {
                valid_text(s, 1024)
                    && (self.choices.is_empty() || self.choices.iter().any(|c| c.value == *s))
            }
            _ => false,
        }
    }

    fn valid(&self) -> bool {
        let mut choices = BTreeSet::new();
        !self.key.is_empty()
            && self.key.len() <= 64
            && self
                .key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && !self.name.is_empty()
            && valid_translations(&self.name, 160)
            && valid_translations(&self.description, 512)
            && self.choices.len() <= 64
            && self.choices.iter().all(|c| {
                !c.value.is_empty()
                    && choices.insert(&c.value)
                    && valid_text(&c.value, 1024)
                    && !c.name.is_empty()
                    && valid_translations(&c.name, 160)
            })
            && self.accepts(&self.default)
    }
}

impl Metadata {
    pub(super) fn fallback(kind: &str) -> Self {
        Self {
            kinds: vec![kind.into()],
            ..Self::default()
        }
    }

    pub(super) fn offline(id: Plugin) -> Self {
        Self {
            kinds: super::bundled_kinds(id),
            ..Self::default()
        }
    }

    pub(super) fn read(bytes: &[u8], kind: &str) -> Result<Self, &'static str> {
        let mut metadata: Self = serde_json::from_slice(bytes).map_err(|_| "invalid")?;
        if metadata.kinds.is_empty() {
            metadata.kinds.push(kind.to_owned());
        }
        if metadata.name.is_empty() || !metadata.valid(kind) {
            return Err("invalid");
        }
        Ok(metadata)
    }

    pub(super) fn valid(&self, kind: &str) -> bool {
        let mut seen = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let kinds = if kind == "multi" {
            self.kinds.len() >= 2
                && self.kinds.iter().all(|id| {
                    matches!(
                        id.as_str(),
                        "archive"
                            | "filesystem"
                            | "viewer"
                            | "terminal"
                            | "content"
                            | "interface"
                            | "service"
                    ) && seen.insert(id)
                })
        } else {
            self.kinds == [kind]
        };
        // Bound each plugin's settings for the Windows environment block.
        kinds
            && valid_translations(&self.name, 160)
            && valid_translations(&self.description, 512)
            && self.settings.len() <= 12
            && self
                .settings
                .iter()
                .all(|s| keys.insert(&s.key) && s.valid())
    }

    pub(super) fn builtin(id: Plugin) -> Self {
        macro_rules! bundled {
            ($family:literal, $name:literal) => {
                include_bytes!(concat!(
                    "../../../internal_plugins/",
                    $family,
                    "/metadata/",
                    $name,
                    ".json"
                ))
            };
        }
        let bytes: &[u8] = match id {
            Plugin::Files => bundled!("files", "files"),
            Plugin::Terminal => bundled!("terminal", "terminal"),
            Plugin::LocalTerminal => bundled!("terminal-local", "local-terminal"),
            Plugin::Raw => bundled!("terminal-local", "raw"),
            Plugin::Serial => bundled!("terminal-local", "serial"),
            Plugin::Telnet => bundled!("terminal-local", "telnet"),
            Plugin::Rclone => bundled!("rclone", "rclone"),
            Plugin::Viewer => bundled!("viewer", "viewer"),
            Plugin::Editor => bundled!("files", "editor"),
            Plugin::Transfers => bundled!("files", "transfers"),
            Plugin::Search => bundled!("files", "search"),
            _ => return Self::offline(id),
        };
        Self::read(bytes, id.kind()).unwrap_or_else(|_| Self::fallback(id.kind()))
    }
}
