//! JSON response of the XML importer. E and F are the serialized emulation
//! and port-forward records. The schema deliberately excludes secrets,
//! startup scripts, key paths, log paths and trust decisions.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Export<E, F> {
    pub rows: Vec<Session<E, F>>,
    /// Only returned by the v2 entry point. Never run these on import or login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Commands>,
    pub excluded: Vec<String>,
    pub unknown_sections: usize,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Commands {
    /// Library path and inert, multiline text for each saved command.
    pub entries: Vec<(String, String)>,
    pub skipped: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Session<E, F> {
    pub name: String,
    pub group: String,
    pub class: u64,
    pub protocol: String,
    pub host: String,
    pub username: String,
    pub port: Option<u16>,
    pub initial_directory: Option<String>,
    pub agent: Option<String>,
    pub prefs: Preferences<E, F>,
    pub report: Report,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_profile: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub profile_font: bool,
    pub also_sftp: bool,
    pub inherited: bool,
    pub external_key: bool,
    pub needs_method: bool,
    pub review: BTreeSet<String>,
    pub unknown: usize,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences<E, F> {
    pub keepalive_secs: Option<u32>,
    pub connect_timeout_secs: Option<u32>,
    pub keepalive_max: Option<u32>,
    pub nodelay: Option<bool>,
    pub compression: Option<bool>,
    pub address_family: Option<u8>,
    pub forwards: Vec<F>,
    pub local_dir: Option<String>,
    pub terminal_scheme: Option<String>,
    pub font_family: Option<String>,
    pub font_size: Option<u16>,
    pub face: Option<Face>,
    pub keymap: Option<Keymap<E>>,
    pub logging: Option<Logging>,
    pub foreground: Option<u32>,
    pub background: Option<u32>,
    pub ansi_colors: Option<[u32; 16]>,
    pub emulation: Option<E>,
    pub cols: Option<u32>,
    pub rows: Option<u32>,
    pub scrollback: Option<u32>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Face {
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Keymap<E> {
    pub layout: Option<E>,
    pub bindings: BTreeMap<String, String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Logging {
    Off,
    Text,
    Raw,
}
