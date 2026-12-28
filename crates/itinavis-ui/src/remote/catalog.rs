//! Only durable connection settings belong here. Credentials stay in the current request.
use super::*;
use crate::terminal::Dimensions;
use itinavis_config::bookmarks::{self, Owner};
use itinavis_terminal::Scheme;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet, hash_map::RandomState},
    hash::BuildHasher,
    io,
    path::Path,
    sync::Mutex,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    Files,
    #[default]
    Terminal,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum FileView {
    Detail,
    Brief,
    Tree,
    Columns,
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Preferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub mode: Option<Mode>,
    /// The server list has its own action, independent of imported connection modes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub double_click: Option<Mode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keepalive_secs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_timeout_secs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keepalive_max: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nodelay: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compression: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address_family: Option<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<itinavis_ssh::PortForward>,
    pub view: Option<FileView>,
    pub local_dir: Option<String>,
    pub remote_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_scheme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u16>,
    /// Connection-only fallback. Keep its origin for the terminal's size menu.
    #[serde(skip)]
    pub server_font_size: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<terminal::Face>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_style: Option<terminal::design::Options>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keymap: Option<terminal::Keymap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logging: Option<terminal::Logging>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ansi_colors: Option<[u32; 16]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emulation: Option<Emulation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cols: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollback: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_identity: Option<String>,
}

impl Preferences {
    pub fn dimensions(&self) -> Dimensions {
        let defaults = Dimensions::default();
        Dimensions::new(
            self.cols.unwrap_or(defaults.cols.into()),
            self.rows.unwrap_or(defaults.rows.into()),
            self.scrollback.unwrap_or(defaults.scrollback as u32),
        )
    }

    pub fn set_imported_dimensions(
        &mut self,
        cols: Option<u32>,
        rows: Option<u32>,
        scrollback: Option<u32>,
    ) {
        // A zero grid is unspecified in a saved profile. Zero history is
        // meaningful and must take precedence over a non-zero default.
        let bounded = Dimensions::new(
            cols.unwrap_or_default(),
            rows.unwrap_or_default(),
            scrollback.unwrap_or_default(),
        );
        self.cols = cols.filter(|&n| n != 0).map(|_| bounded.cols.into());
        self.rows = rows.filter(|&n| n != 0).map(|_| bounded.rows.into());
        self.scrollback = scrollback.map(|_| bounded.scrollback as u32);
    }

    pub fn scheme(&self) -> Option<Scheme> {
        let key = self.terminal_scheme.as_deref()?;
        Scheme::ALL.into_iter().find(|s| s.key() == key)
    }

    pub fn resolved(&self, defaults: &Self) -> Self {
        // A named server design takes precedence over the server-list appearance.
        let mut base;
        let defaults = if self.terminal_profile.is_some() {
            base = defaults.clone();
            base.clear_appearance();
            &base
        } else {
            defaults
        };
        // Choosing a built-in scheme also replaces the defaults' custom palette.
        let inherited = self.terminal_scheme.is_none().then_some(defaults);
        Self {
            description: self.description.clone(),
            font_family: self
                .font_family
                .clone()
                .or_else(|| defaults.font_family.clone()),
            font_size: self.font_size.or(defaults.font_size),
            server_font_size: None,
            face: self.face.or(defaults.face),
            terminal_style: self
                .terminal_style
                .clone()
                .or_else(|| defaults.terminal_style.clone()),
            keymap: self.keymap.clone().or_else(|| defaults.keymap.clone()),
            logging: self.logging.or(defaults.logging),
            foreground: self
                .foreground
                .or_else(|| inherited.and_then(|d| d.foreground)),
            background: self
                .background
                .or_else(|| inherited.and_then(|d| d.background)),
            ansi_colors: self
                .ansi_colors
                .or_else(|| inherited.and_then(|d| d.ansi_colors)),
            mode: self.mode.or(defaults.mode),
            double_click: self.double_click.or(defaults.double_click),
            keepalive_secs: self.keepalive_secs.or(defaults.keepalive_secs),
            connect_timeout_secs: self.connect_timeout_secs.or(defaults.connect_timeout_secs),
            nodelay: self.nodelay.or(defaults.nodelay),
            compression: self.compression.or(defaults.compression),
            address_family: self.address_family.or(defaults.address_family),
            keepalive_max: self.keepalive_max.or(defaults.keepalive_max),
            // Bindings are always an explicit property of one SSH profile.
            forwards: self.forwards.clone(),
            last_identity: self.last_identity.clone(),
            emulation: self.emulation.or(defaults.emulation),
            cols: self.cols.or(defaults.cols),
            rows: self.rows.or(defaults.rows),
            scrollback: self.scrollback.or(defaults.scrollback),
            view: self.view.or(defaults.view),
            local_dir: self
                .local_dir
                .clone()
                .or_else(|| defaults.local_dir.clone()),
            remote_dir: self
                .remote_dir
                .clone()
                .or_else(|| defaults.remote_dir.clone()),
            terminal_profile: self
                .terminal_profile
                .clone()
                .or_else(|| defaults.terminal_profile.clone()),
            terminal_scheme: self
                .terminal_scheme
                .clone()
                .or_else(|| defaults.terminal_scheme.clone()),
        }
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self
            .terminal_profile
            .as_deref()
            .is_some_and(|s| !valid_name(s) || s.chars().count() > 80)
        {
            return Err("server.font.style_error");
        }
        if self.keepalive_max.is_some_and(|v| v > 255) {
            return Err("server.transport.keepalive_max_error");
        }
        if !matches!(self.address_family, None | Some(0 | 4 | 6)) {
            return Err("server.transport.ip_family");
        }
        if self.terminal_style.as_ref().is_some_and(|s| !s.valid()) {
            return Err("server.font.style_error");
        }
        if self.face.is_some_and(|f| !(1..=1000).contains(&f.weight)) {
            return Err("server.font.style_error");
        }
        if self.keymap.as_ref().is_some_and(|map| !map.valid()) {
            return Err("server.terminal.map_error");
        }
        if self
            .font_family
            .as_ref()
            .is_some_and(|s| !valid_name(s) || s.chars().count() > 128)
        {
            return Err("server.font.error");
        }
        if self
            .font_size
            .is_some_and(|n| !terminal::FontSize::RANGE.contains(&n))
        {
            return Err("server.font.size_error");
        }
        if self
            .foreground
            .iter()
            .chain(&self.background)
            .chain(self.ansi_colors.iter().flatten())
            .any(|&v| v > 0xffffff)
        {
            return Err("server.colors.rgb_error");
        }
        if self.keepalive_secs.is_some_and(|n| n > 3600) {
            return Err("server.transport.keepalive_error");
        }
        if self
            .connect_timeout_secs
            .is_some_and(|n| !(1..=600).contains(&n))
        {
            return Err("server.transport.timeout_error");
        }
        let mut active = BTreeSet::new();
        if self
            .forwards
            .iter()
            .any(|f| !f.validate() || (f.enabled && !active.insert((f.remote, f.listen_port))))
        {
            return Err("server.connection.forward_error");
        }
        if self.cols.is_some_and(|n| !Dimensions::COLS.contains(&n)) {
            return Err("server.terminal.cols_error");
        }
        if self.rows.is_some_and(|n| !Dimensions::ROWS.contains(&n)) {
            return Err("server.terminal.rows_error");
        }
        if self
            .scrollback
            .is_some_and(|n| n > Dimensions::MAX_SCROLLBACK)
        {
            return Err("server.terminal.scrollback_error");
        }
        if let Some(path) = self.remote_dir.as_deref()
            && (!path.starts_with('/')
                || path.starts_with("//")
                || path.contains('\\')
                || path.contains(char::is_control)
                || path.split('/').any(|p| matches!(p, "." | "..")))
        {
            return Err("server.layout.remote_error");
        }
        if let Some(path) = self.local_dir.as_deref()
            && (!Path::new(path).is_absolute() || path.contains(char::is_control))
        {
            return Err("server.layout.local_error");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
    pub id: u64,
    pub name: String,
    pub group: String,
    pub favorite: bool,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub private_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub prefs: Preferences,
}

pub(super) fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.contains(char::is_control)
}

pub(super) fn valid_group(group: &str) -> bool {
    group.is_empty()
        || (group.split('/').count() <= 32
            && group
                .split('/')
                .all(|name| valid_name(name) && !matches!(name, "." | "..")))
}

impl Profile {
    pub fn list_action(&self, defaults: &Preferences) -> Mode {
        if self.storage.is_some() {
            Mode::Files
        } else {
            let mode = self.prefs.double_click.or(defaults.double_click);
            SshChannels::current()
                .resolve(mode)
                .or(mode)
                .unwrap_or_default()
        }
    }

    pub fn connection_prefs(&self, defaults: &Preferences) -> Preferences {
        let mut prefs = self.prefs.resolved(defaults);
        prefs.font_size = self.prefs.font_size;
        prefs.server_font_size = defaults.font_size;
        if self.storage.is_some() {
            prefs.mode = Some(Mode::Files);
        }
        prefs
    }

    pub fn unavailable(&self) -> bool {
        self.disabled_reason().is_some()
    }
    /// Leaving the name empty keeps the profile portable between OS accounts.
    pub fn effective_user(&self) -> String {
        if self.storage.is_none() && self.user.is_empty() {
            profiles::system_user()
        } else {
            self.user.clone()
        }
    }

    pub fn caption(&self) -> String {
        self.storage.as_ref().map_or_else(
            || format!("{}@{}:{}", self.effective_user(), self.host, self.port),
            Storage::title,
        )
    }
    pub fn same_endpoint(&self, other: &Self) -> bool {
        if self.storage.is_some() || other.storage.is_some() {
            return self.storage == other.storage;
        }
        self.host == other.host && self.port == other.port && self.user == other.user
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(storage) = &self.storage {
            storage.validate()?;
            if !valid_group(&self.group) {
                return Err("server.groups.error");
            }
            return self.prefs.validate();
        }
        if !itinavis_ssh::valid_host(&self.host) {
            return Err("ssh.profile.invalid_host");
        }
        if self.port == 0 {
            return Err("ssh.profile.invalid_port");
        }
        if !self.user.is_empty() && !valid_name(&self.user) {
            return Err("ssh.profile.invalid_user");
        }
        if self.agent.as_deref().is_some_and(|s| {
            !matches!(
                s,
                "ssh_agent"
                    | "ssh_public_auto"
                    | "ssh_prompts_auto"
                    | "ssh_pageant"
                    | "ssh_interactive"
                    | "ssh_only_name"
                    | "ssh_only_key"
                    | "ssh_only_password"
            )
        }) || (self.agent.as_deref() == Some("ssh_only_key") && self.private_key.is_empty())
            || self.private_key.contains(char::is_control)
            || self.private_key.contains("PRIVATE KEY-----")
        {
            return Err("server.key_error");
        }
        if !valid_group(&self.group) {
            return Err("server.groups.error");
        }
        self.prefs.validate()
    }

    pub fn options(&self, password: String) -> Options {
        Options {
            host: self.host.clone(),
            port: self.port,
            user: self.effective_user(),
            password,
            private_key: (!self.private_key.is_empty()).then(|| self.private_key.clone().into()),
            agent: match self.agent.as_deref() {
                Some("ssh_agent") => Some(itinavis_ssh::Agent::OpenSsh),
                Some("ssh_pageant") => Some(itinavis_ssh::Agent::Pageant),
                _ => None,
            },
            trusted_fingerprint: None,
            challenges: None,
        }
    }

    pub fn method(&self, provided: bool) -> AuthMethod {
        match self.agent.as_deref() {
            Some("ssh_public_auto") => AuthMethod::PublicKey,
            Some("ssh_prompts_auto") => AuthMethod::PreferInteractive,
            Some("ssh_agent") => AuthMethod::Agent(itinavis_ssh::Agent::OpenSsh),
            Some("ssh_pageant") => AuthMethod::Agent(itinavis_ssh::Agent::Pageant),
            Some("ssh_interactive") => AuthMethod::Interactive,
            Some("ssh_only_name") => AuthMethod::Name,
            Some("ssh_only_password") => AuthMethod::Password,
            _ if !self.private_key.is_empty() => AuthMethod::Key(self.private_key.clone().into()),
            _ if provided => AuthMethod::Password,
            _ => AuthMethod::Auto,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    host: String,
    port: u16,
    user: String,
    private_key: String,
    terminal_scheme: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ColorPreset {
    pub scheme: String,
    pub foreground: u32,
    pub background: u32,
    pub ansi: [u32; 16],
}

impl ColorPreset {
    pub fn preferences(&self) -> Preferences {
        Preferences {
            terminal_scheme: Some(self.scheme.clone()),
            foreground: Some(self.foreground),
            background: Some(self.background),
            ansi_colors: Some(self.ansi),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    version: u8,
    pub profiles: Vec<Profile>,
    pub groups: Vec<String>,
    pub defaults: Preferences,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub palettes: BTreeMap<String, ColorPreset>,
    pub recent: Vec<u64>,
    pub alphabetic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    migrating: bool,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            version: 1,
            profiles: Vec::new(),
            groups: Vec::new(),
            defaults: Default::default(),
            palettes: Default::default(),
            recent: Vec::new(),
            alphabetic: false,
            migrating: false,
        }
    }
}

impl Catalog {
    pub fn keys_for(&self, profile: &Profile) -> Vec<PathBuf> {
        self.profiles
            .iter()
            .filter(|p| p.same_endpoint(profile) && !p.private_key.is_empty())
            .map(|p| PathBuf::from(&p.private_key))
            .collect()
    }
    pub fn profile(&self, id: u64) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn new_id(&self) -> u64 {
        // An id is independent of the endpoint and does not get recycled after deletion.
        loop {
            let id = RandomState::new().hash_one(self.profiles.len());
            if id != 0 && self.profile(id).is_none() {
                return id;
            }
        }
    }

    pub fn ensure_group(&mut self, group: &str) -> Result<(), &'static str> {
        if !valid_group(group) {
            return Err("server.groups.error");
        }
        let mut path = String::new();
        for part in group.split('/').filter(|s| !s.is_empty()) {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(part);
            if !self.groups.contains(&path) {
                self.groups.push(path.clone());
            }
        }
        Ok(())
    }

    pub fn rename_group(&mut self, old: &str, new: &str) -> Result<(), &'static str> {
        if old.is_empty()
            || new.is_empty()
            || !valid_group(new)
            || self.groups.iter().any(|g| g == new)
            || new.starts_with(&format!("{old}/"))
        {
            return Err("server.groups.error");
        }
        let prefix = format!("{old}/");
        if let Some((parent, _)) = new.rsplit_once('/') {
            self.ensure_group(parent)?;
        }
        for group in self
            .groups
            .iter_mut()
            .chain(self.profiles.iter_mut().map(|p| &mut p.group))
        {
            if group == old || group.starts_with(&prefix) {
                group.replace_range(..old.len(), new);
            }
        }
        self.validate()
    }

    pub fn save_profile(&mut self, profile: Profile) -> Result<(), &'static str> {
        self.ensure_group(&profile.group)?;
        if let Some(slot) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *slot = profile;
        } else {
            self.profiles.push(profile);
        }
        self.validate()
    }

    /// A folder can only be removed when every child was in the selection.
    /// Walk up from excluded rows so a missing leaf protects all its parents.
    pub fn retain_complete_groups(&self, ids: &BTreeSet<u64>, groups: &mut BTreeSet<String>) {
        if groups.is_empty() {
            return;
        }
        let paths: HashSet<_> = self.groups.iter().map(String::as_str).collect();
        groups.retain(|group| paths.contains(group.as_str()));
        fn protect(groups: &mut BTreeSet<String>, mut group: &str) {
            while !group.is_empty() {
                groups.remove(group);
                group = group.rsplit_once('/').map_or("", |(parent, _)| parent);
            }
        }
        for profile in &self.profiles {
            if !ids.contains(&profile.id) {
                protect(groups, &profile.group);
            }
        }
        for path in &self.groups {
            if !groups.contains(path)
                && let Some((parent, _)) = path.rsplit_once('/')
            {
                protect(groups, parent);
            }
        }
    }

    pub fn remove(&mut self, ids: &BTreeSet<u64>) {
        self.profiles.retain(|p| !ids.contains(&p.id));
        self.recent.retain(|id| !ids.contains(id));
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 {
            return Err("ssh.profile.read_error");
        }
        self.defaults.validate()?;
        for (name, preset) in &self.palettes {
            let p = preset.preferences();
            if !valid_name(name) || name.chars().count() > 80 || p.scheme().is_none() {
                return Err("server.colors.error");
            }
            p.validate()?;
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let groups: HashSet<_> = self.groups.iter().map(String::as_str).collect();
        if groups.len() != self.groups.len()
            || groups.iter().any(|s| {
                s.is_empty()
                    || !valid_group(s)
                    || s.rsplit_once('/')
                        .is_some_and(|(parent, _)| !groups.contains(parent))
            })
        {
            return Err("server.groups.error");
        }
        for p in &self.profiles {
            p.validate()?;
            if !valid_name(&p.name)
                || !names.insert((&p.group, p.name.to_lowercase()))
                || p.id == 0
                || !ids.insert(p.id)
                || !p.group.is_empty() && !groups.contains(p.group.as_str())
            {
                return Err("ssh.profile.invalid_name");
            }
        }
        let mut recent = HashSet::new();
        if self
            .recent
            .iter()
            .any(|id| !ids.contains(id) || !recent.insert(id))
        {
            return Err("ssh.profile.read_error");
        }
        Ok(())
    }
}

static EDIT: Mutex<()> = Mutex::new(());

fn read(path: &Path) -> io::Result<Catalog> {
    let Some(value) = settings::read_json::<Option<serde_json::Value>>(path)? else {
        return if path.try_exists()? {
            Err(io::ErrorKind::InvalidData.into())
        } else {
            Ok(Catalog::default())
        };
    };
    let invalid = io::ErrorKind::InvalidData;
    let mut catalog: Catalog = if value.get("version").is_some_and(|v| v.is_number()) {
        serde_json::from_value(value)?
    } else {
        let old: BTreeMap<String, Legacy> = serde_json::from_value(value)?;
        let mut catalog = Catalog {
            migrating: true,
            ..Default::default()
        };
        for (name, p) in old {
            catalog.profiles.push(Profile {
                storage: None,
                id: catalog.new_id(),
                name,
                group: String::new(),
                favorite: false,
                host: p.host,
                port: p.port,
                user: p.user,
                private_key: p.private_key,
                agent: None,
                prefs: Preferences {
                    terminal_scheme: p.terminal_scheme,
                    ..Default::default()
                },
            });
        }
        catalog.validate().map_err(|_| invalid)?;
        // Persist the ids first. A failed bookmark write leaves this migration retryable.
        settings::write_json(path, &catalog)?;
        catalog
    };
    catalog.validate().map_err(|_| invalid)?;
    if catalog.migrating {
        let ids = catalog
            .profiles
            .iter()
            .map(|p| {
                (
                    Owner::Sftp {
                        profile: p.name.clone(),
                        host: p.host.clone(),
                        port: p.port,
                        user: p.user.clone(),
                    },
                    p.id,
                )
            })
            .collect();
        bookmarks::migrate(&path.with_file_name("bookmarks.json"), &ids)?;
        catalog.migrating = false;
        settings::write_json(path, &catalog)?;
    }
    Ok(catalog)
}

pub(super) fn load(path: &Path) -> io::Result<Catalog> {
    let _guard = EDIT.lock().unwrap_or_else(|e| e.into_inner());
    read(path)
}

pub(super) fn save(
    path: &Path,
    previous: &Catalog,
    next: Catalog,
) -> Result<Catalog, &'static str> {
    save_change(path, previous, next, false)
}

#[derive(Serialize, Deserialize)]
struct Undo {
    before: Catalog,
    after: Catalog,
}

pub(super) fn before_import(path: &Path, current: &Catalog) -> Result<Catalog, &'static str> {
    let mut undo: Undo = serde_json::from_slice(
        &std::fs::read(path.with_extension("before-toml.json"))
            .map_err(|_| "legacy.undo.no_backup")?,
    )
    .map_err(|_| "legacy.undo.no_backup")?;
    undo.after.recent.clone_from(&current.recent);
    if &undo.after != current {
        return Err("ssh.profile.conflict");
    }
    undo.before.validate()?;
    Ok(undo.before)
}

pub(super) fn save_change(
    path: &Path,
    previous: &Catalog,
    mut next: Catalog,
    importing: bool,
) -> Result<Catalog, &'static str> {
    let _guard = EDIT.lock().unwrap_or_else(|e| e.into_inner());
    let current = read(path).map_err(|_| "ssh.profile.read_error")?;
    // A login updates recent history without superseding an outstanding editor.
    let mut expected = previous.clone();
    expected.recent.clone_from(&current.recent);
    if expected != current {
        return Err("ssh.profile.conflict");
    }
    next.recent = current
        .recent
        .into_iter()
        .filter(|id| next.profile(*id).is_some())
        .collect();
    next.validate()?;
    if path.is_file()
        && next.profiles.iter().any(|p| p.storage.is_some())
        && !previous.profiles.iter().any(|p| p.storage.is_some())
    {
        let backup = path.with_extension("before-storage.json");
        if !backup.exists() {
            let mut out =
                std::fs::File::create_new(backup).map_err(|_| "ssh.profile.write_error")?;
            let mut input = std::fs::File::open(path).map_err(|_| "ssh.profile.read_error")?;
            io::copy(&mut input, &mut out)
                .and_then(|_| out.sync_all())
                .map_err(|_| "ssh.profile.write_error")?;
        }
    }
    if importing {
        let backup = Undo {
            before: expected,
            after: next.clone(),
        };
        settings::write_json(&path.with_extension("before-toml.json"), &backup)
            .map_err(|_| "ssh.profile.write_error")?;
    }
    settings::write_json(path, &next).map_err(|_| "ssh.profile.write_error")?;
    Ok(next)
}

pub(super) fn connected(path: &Path, id: u64) -> io::Result<Catalog> {
    let _guard = EDIT.lock().unwrap_or_else(|e| e.into_inner());
    let mut next = read(path)?;
    if next.profile(id).is_some() {
        next.recent.retain(|other| *other != id);
        next.recent.insert(0, id);
        next.recent.truncate(30);
        settings::write_json(path, &next)?;
    }
    Ok(next)
}
