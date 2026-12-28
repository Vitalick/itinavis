use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

// ':' is forbidden in command paths. Keep optional tree metadata in the
// same locked, atomically replaced file as the commands it describes.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Entries {
    #[serde(default, rename = ":tree", skip_serializing_if = "Tree::is_default")]
    pub(super) tree: Tree,
    #[serde(flatten)]
    pub(super) commands: BTreeMap<String, Command>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Tree {
    pub(super) order: super::sidebar_tree::TreeOrder,
    pub(super) manual: Vec<String>,
    // A trailing slash distinguishes a folder from a same-named legacy command.
    pub(super) folders: std::collections::BTreeSet<String>,
}

impl Tree {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

impl std::ops::Deref for Entries {
    type Target = BTreeMap<String, Command>;
    fn deref(&self) -> &Self::Target {
        &self.commands
    }
}

impl std::ops::DerefMut for Entries {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.commands
    }
}

impl Entries {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn valid(&self) -> bool {
        self.len() <= 2000
            && self.iter().all(|(n, command)| command.valid(n))
            && self.tree.folders.iter().all(|folder| {
                folder
                    .strip_suffix('/')
                    .is_some_and(|path| valid(path, "x"))
            })
            && self
                .tree
                .manual
                .iter()
                .all(|item| valid(item.strip_suffix('/').unwrap_or(item), "x"))
    }
}

#[cfg(test)]
impl<const N: usize> From<[(String, Command); N]> for Entries {
    fn from(value: [(String, Command); N]) -> Self {
        Self {
            commands: value.into(),
            ..Default::default()
        }
    }
}
const LIMIT: u64 = 4 * 1024 * 1024;
pub(super) const PARAMETER: &str = "{{value}}";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CommandOptions {
    pub(super) description: String,
    pub(super) icon_color: Option<u32>,
    pub(super) hide_tooltip: bool,
    pub(super) send_string: bool,
}

impl CommandOptions {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

// Plain commands keep the original string representation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Command {
    Plain(String),
    Template {
        body: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        #[serde(default, skip_serializing_if = "CommandOptions::is_default")]
        options: CommandOptions,
    },
}

impl Command {
    pub(super) fn new(body: String, prompt: &str) -> Self {
        let prompt = prompt.trim();
        if !prompt.is_empty() && body.contains(PARAMETER) {
            Self::Template {
                body,
                prompt: Some(prompt.to_owned()),
                language: None,
                options: CommandOptions::default(),
            }
        } else {
            Self::Plain(body)
        }
    }

    pub(super) fn body(&self) -> &str {
        match self {
            Self::Plain(body) | Self::Template { body, .. } => body,
        }
    }

    pub(super) fn prompt(&self) -> Option<&str> {
        match self {
            Self::Plain(_) => None,
            Self::Template { prompt, .. } => prompt.as_deref(),
        }
    }

    pub(super) fn with_options(self, language: &str, options: CommandOptions) -> Self {
        let (body, prompt) = match self {
            Self::Plain(body) => (body, None),
            Self::Template { body, prompt, .. } => (body, prompt),
        };
        if prompt.is_none() && language == "plain" && options.is_default() {
            return Self::Plain(body);
        }
        Self::Template {
            body,
            prompt,
            options,
            language: (language != "plain").then(|| language.to_owned()),
        }
    }

    pub(super) fn options(&self) -> &CommandOptions {
        static DEFAULT: std::sync::LazyLock<CommandOptions> =
            std::sync::LazyLock::new(Default::default);
        match self {
            Self::Plain(_) => &DEFAULT,
            Self::Template { options, .. } => options,
        }
    }

    pub(super) fn tooltip(&self, name: &str) -> Option<String> {
        let options = self.options();
        (!options.hide_tooltip).then(|| {
            if options.description.is_empty() {
                name.to_owned()
            } else {
                format!("{name}\n{}", options.description)
            }
        })
    }

    pub(super) fn icon_color(&self) -> Option<gpui_kit::Hsla> {
        self.options()
            .icon_color
            .map(|color| gpui_kit::rgb(color).into())
    }

    pub(super) fn language(&self) -> &str {
        match self {
            Self::Plain(_) => "plain",
            Self::Template { language, .. } => language.as_deref().unwrap_or("plain"),
        }
    }

    pub(super) fn valid(&self, name: &str) -> bool {
        let options = self.options();
        valid(name, self.body())
            && options.description.len() <= 1024
            && !options.description.contains(char::is_control)
            && options.icon_color.is_none_or(|color| color <= 0xffffff)
            && matches!(
                self.language(),
                "plain" | "sh" | "bash" | "cmd" | "powershell"
            )
            && self.prompt().is_none_or(|prompt| {
                self.body().contains(PARAMETER)
                    && !prompt.trim().is_empty()
                    && prompt.len() <= 256
                    && !prompt.contains(char::is_control)
            })
    }
}

fn read_file(path: &Path) -> io::Result<zeroize::Zeroizing<String>> {
    let mut text = zeroize::Zeroizing::new(String::new());
    File::open(path)?
        .take(LIMIT + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > LIMIT {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(text)
}

pub(super) fn valid(name: &str, body: &str) -> bool {
    name.len() <= 256
        && !name.contains(['\\', ':'])
        && !name.contains(char::is_control)
        && name
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && part.trim() == part)
        && body.len() <= 65536
        && !body.trim().is_empty()
        && !body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
}

pub(super) fn load(path: &Path) -> io::Result<Entries> {
    match read_file(path) {
        Ok(text) => {
            let entries: Entries =
                serde_json::from_str(&text).map_err(|_| io::ErrorKind::InvalidData)?;
            if !entries.valid() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(entries)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Entries::new()),
        Err(e) => Err(e),
    }
}

pub(super) fn update(path: &Path, expected: &Entries, entries: &Entries) -> io::Result<()> {
    if !entries.valid() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = serde_json::to_vec_pretty(entries)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let guard = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .read(true)
        .open(path.with_extension("lock"))?;
    guard.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?;
    if &load(path)? != expected {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    itinavis_config::write_config(path, &bytes)
}

/// The user approved exact names in the preview. If a later edit took one
/// of them, reject the batch before writing anything. Keep local templates.
pub(super) fn import_commands(
    path: &Path,
    commands: &[(String, String)],
    save_settings: impl FnOnce() -> io::Result<()>,
) -> io::Result<Entries> {
    let before = load(path)?;
    let mut next = before.clone();
    for (name, body) in commands {
        if !valid(name, body) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(existing) = next.get(name) {
            if existing.body() != body {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            continue;
        }
        next.insert(name.clone(), Command::Plain(body.clone()));
        if next.len() > 2000 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if next == before {
        save_settings()?;
    } else {
        update(path, &before, &next)?;
        if let Err(error) = save_settings() {
            // Refuse to overwrite any intervening edit during rollback.
            update(path, &next, &before)?;
            return Err(error);
        }
    }
    Ok(next)
}

#[derive(Deserialize)]
struct Snippet {
    name: String,
    body: String,
}

#[derive(Deserialize)]
struct Folder {
    name: String,
    #[serde(default)]
    commands: Vec<Snippet>,
    #[serde(default)]
    folders: Vec<Folder>,
}

impl Folder {
    fn gather(self, parent: &str, out: &mut Entries) -> io::Result<()> {
        for command in self.commands {
            let path = format!("{parent}{}", command.name);
            if command.name.contains('/')
                || !valid(&path, &command.body)
                || out.len() >= 2000
                || out.insert(path, Command::Plain(command.body)).is_some()
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        for folder in self.folders {
            if folder.name.contains('/') || !valid(&folder.name, "x") {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let path = format!("{parent}{}/", folder.name);
            if path.len() > 256 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            folder.gather(&path, out)?;
        }
        Ok(())
    }
}

/// Keep only explicitly selected command bodies. Ignore sessions, login sequences and paths.
pub(super) fn legacy(path: &Path) -> io::Result<Entries> {
    let text = read_file(path)?;
    let root: Folder = toml::from_str(&text).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut out = Entries::new();
    root.gather("", &mut out)?;
    if out.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_commands_reject_unresolved_collisions_without_changing_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.json");
        let name = format!("A{}/тэ", "я".repeat(125));
        assert_eq!(name.len(), 256);
        let incoming = [(name.clone(), "one".into()), (name.clone(), "two".into())];
        assert_eq!(
            import_commands(&path, &incoming, || Ok(()))
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(!path.exists());
        let saved = import_commands(&path, &incoming[..1], || Ok(())).unwrap();
        assert_eq!(saved[&name].body(), "one");
        assert!(import_commands(&path, &incoming[1..], || Ok(())).is_err());
        assert_eq!(load(&path).unwrap(), saved);
    }

    #[test]
    fn xml_commands_are_additive_repeatable_and_rolled_back_with_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.json");
        let before = Entries::from([("Team/Run".into(), Command::new("{{value}}".into(), "Name"))]);
        update(&path, &Entries::new(), &before).unwrap();
        let incoming = [
            ("Team/Run".into(), "{{value}}".into()),
            ("Team/Alternate".into(), "echo 1\n".into()),
            ("Tools/Next".into(), "echo ".into()),
        ];
        assert!(
            import_commands(&path, &incoming, || Err(
                io::ErrorKind::PermissionDenied.into()
            ))
            .is_err()
        );
        assert_eq!(load(&path).unwrap(), before);
        let merged = import_commands(&path, &incoming, || Ok(())).unwrap();
        assert_eq!(merged.len(), 3);
        assert_eq!(merged["Team/Run"].prompt(), Some("Name"));
        assert_eq!(merged["Team/Alternate"].body(), "echo 1\n");
        assert_eq!(merged["Tools/Next"].body(), "echo ");
        assert_eq!(
            import_commands(&path, &incoming, || Ok(())).unwrap(),
            merged
        );
        assert!(import_commands(&path, &[("../Bad".into(), "text".into())], || Ok(())).is_err());
        assert_eq!(load(&path).unwrap(), merged);
    }

    #[test]
    fn prompts_round_trip_without_rewriting_plain_templates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.json");
        fs::write(
            &path,
            r#"{"Echo":"echo {{value}}","Git/Status":"git status"}"#,
        )
        .unwrap();
        let original = load(&path).unwrap();
        assert_eq!(original["Echo"].prompt(), None);
        let mut next = original.clone();
        let body = "cd \"{{value}}\"\n\n  git status\n";
        next.insert(
            "Tools/Git".into(),
            Command::new(body.into(), "Путь к папке"),
        );
        update(&path, &original, &next).unwrap();
        let stored = load(&path).unwrap();
        assert_eq!(stored, next);
        assert_eq!(stored["Tools/Git"].prompt(), Some("Путь к папке"));
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["Git/Status"], "git status");
        assert_eq!(json["Echo"], "echo {{value}}");
        assert_eq!(json["Tools/Git"]["body"], body);
        assert_eq!(Command::new(body.into(), "  ").prompt(), None);
        assert_eq!(Command::new("pwd".into(), "Unused").prompt(), None);
        assert!(!Command::new(body.into(), "a\nb").valid("Git"));
        assert!(!Command::new(body.into(), &"a".repeat(257)).valid("Git"));
    }

    #[test]
    fn command_properties_round_trip_without_changing_the_template() {
        let options = CommandOptions {
            icon_color: Some(0x3479a1),
            description: "Current repository".into(),
            ..Default::default()
        };
        let command = Command::new(r"cd C:\new\{{value}}".into(), "Project")
            .with_options("powershell", options);
        let mut saved: Command =
            serde_json::from_slice(&serde_json::to_vec(&command).unwrap()).unwrap();
        assert_eq!(saved, command);
        assert!(saved.valid("Tools/Change directory"));
        assert_eq!(
            saved.tooltip("Change directory").unwrap(),
            "Change directory\nCurrent repository"
        );
        if let Command::Template { options, .. } = &mut saved {
            options.hide_tooltip = true;
            options.icon_color = Some(0x1000000);
        }
        assert!(saved.tooltip("Change directory").is_none());
        assert!(!saved.valid("Change directory"));
    }

    #[test]
    fn legacy_commands_are_inert_until_individually_saved() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sessions.toml");
        let store = dir.path().join("saved.json");
        fs::write(
            &file,
            r#"name="Sessions"
[[sessions]]
name="Ignore"
password="EXCLUDED"
[[folders]]
name="Серверы"
[[folders.commands]]
name="путь"
body="pwd"
[[folders.commands]]
name="other"
body="Get-Location"
"#,
        )
        .unwrap();
        let imported = legacy(&file).unwrap();
        assert_eq!(imported.len(), 2);
        assert!(!store.exists());
        let name = "Серверы/путь";
        let entries = Entries::from([(name.to_owned(), imported[name].clone())]);
        update(&store, &Entries::new(), &entries).unwrap();
        assert_eq!(load(&store).unwrap(), entries);
        let text = fs::read_to_string(&store).unwrap();
        assert!(!text.contains("EXCLUDED") && !text.contains("other"));
        assert!(update(&store, &Entries::new(), &Entries::new()).is_err());
        assert_eq!(load(&store).unwrap(), entries);
        update(&store, &entries, &Entries::new()).unwrap();
        assert!(load(&store).unwrap().is_empty());
    }
    #[test]
    fn unsafe_folders_and_terminal_controls_are_rejected() {
        for name in ["", "a//b", "../dir", "folder/..", "a\\b", "foo\nbar"] {
            assert!(!valid(name, "pwd"))
        }
        assert!(!valid("text", "\x1b[2J"));
        assert!(valid("tools/location", "pwd\nGet-Location"));
    }
}
