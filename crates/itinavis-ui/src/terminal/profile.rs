//! Terminal choices for SSH profiles. Only named keys can be remapped.
//! Imported bindings cannot send arbitrary strings, run scripts or launch programs.
use super::{Emulation, Keystroke, Modifiers, key_bytes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Face {
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

impl Default for Face {
    fn default() -> Self {
        Self {
            weight: 400,
            italic: false,
            underline: false,
            strike: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Logging {
    Off,
    Text,
    Raw,
}

impl Logging {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => "server.terminal.log_off",
            Self::Text => "terminal.log.text",
            Self::Raw => "terminal.log.raw",
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Keymap {
    pub layout: Option<Emulation>,
    pub bindings: BTreeMap<String, String>,
}

impl Keymap {
    pub(crate) const KEYS: &[&str] = &[
        "backspace",
        "delete",
        "insert",
        "home",
        "end",
        "pageup",
        "pagedown",
        "up",
        "down",
        "left",
        "right",
        "tab",
        "escape",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
    ];
    pub(crate) const CODES: &[&str] = &["BS", "DEL"];
    pub(crate) fn valid(&self) -> bool {
        self.bindings.iter().all(|(from, to)| {
            Self::KEYS.contains(&from.as_str())
                && (Self::KEYS.contains(&to.as_str()) || Self::CODES.contains(&to.as_str()))
        })
    }

    pub(super) fn encode(
        &self,
        key: &Keystroke,
        application: bool,
        emulation: Emulation,
    ) -> Option<Vec<u8>> {
        let layout = self.layout.unwrap_or(emulation);
        if key.modifiers == Modifiers::default()
            && let Some(target) = self.bindings.get(&key.key)
        {
            return match target.as_str() {
                "BS" => Some(vec![8]),
                "DEL" => Some(vec![127]),
                name if Self::KEYS.contains(&name) => key_bytes(
                    &Keystroke {
                        key: name.to_owned(),
                        ..Default::default()
                    },
                    application,
                    layout,
                ),
                _ => None,
            };
        }
        key_bytes(key, application, layout)
    }
}
