//! The XML plan keeps source order throughout the preview. Indices identify
//! original records even if names collide or a tree is collapsed or filtered.
use super::*;
use crate::terminal::Library;

const TAKEN: &str = "legacy.xml.name_taken";
const IDENTICAL: &str = "legacy.xml.identical";
const UNREADABLE: &str = "legacy.xml.commands_error";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Servers,
    Commands,
}

#[derive(Clone, Copy)]
pub(super) enum Entry {
    Server(usize),
    Command(usize),
}

#[derive(Clone, Copy)]
pub(super) struct State {
    pub checked: bool,
    pub selectable: bool,
    pub issue: bool,
}

impl State {
    pub fn in_scope(self, issues_only: bool) -> bool {
        self.selectable && (!issues_only || self.issue)
    }
}

impl Section {
    pub fn entry(self, index: usize) -> Entry {
        match self {
            Self::Servers => Entry::Server(index),
            Self::Commands => Entry::Command(index),
        }
    }

    pub fn entries(self, plan: &Plan) -> impl Iterator<Item = Entry> + use<> {
        let n = match self {
            Self::Servers => plan.rows.len(),
            Self::Commands => plan.commands.len(),
        };
        (0..n).map(move |i| self.entry(i))
    }
}

impl Entry {
    pub fn state(self, plan: &Plan) -> State {
        match self {
            Self::Server(i) => {
                let row = &plan.rows[i];
                State {
                    checked: row.checked,
                    selectable: row.selectable(),
                    issue: row.has_issue(),
                }
            }
            Self::Command(i) => {
                let row = &plan.commands[i];
                State {
                    checked: row.checked,
                    selectable: row.selectable(),
                    issue: row.reason.is_some(),
                }
            }
        }
    }

    pub fn set_checked(self, plan: &mut Plan, checked: bool) {
        match self {
            Self::Server(i) => plan.rows[i].checked = checked,
            Self::Command(i) => plan.commands[i].checked = checked,
        }
    }

    pub fn destination(self, plan: &Plan) -> (&str, &str) {
        match self {
            Self::Server(i) => (&plan.rows[i].group, &plan.rows[i].name),
            Self::Command(i) => (&plan.commands[i].group, &plan.commands[i].name),
        }
    }
}

fn path(group: &str, name: &str) -> String {
    if group.is_empty() {
        name.to_owned()
    } else {
        format!("{group}/{name}")
    }
}

pub(super) struct CommandChoice {
    pub group: String,
    pub name: String,
    pub body: String,
    pub checked: bool,
    pub reason: Option<&'static str>,
}

impl From<(String, String)> for CommandChoice {
    fn from((key, body): (String, String)) -> Self {
        let (group, name) = key.rsplit_once('/').unwrap_or(("", &key));
        Self {
            group: group.to_owned(),
            name: name.to_owned(),
            body,
            checked: true,
            reason: None,
        }
    }
}

impl CommandChoice {
    pub fn path(&self) -> String {
        path(&self.group, &self.name)
    }

    pub fn selectable(&self) -> bool {
        !matches!(self.reason, Some(IDENTICAL | UNREADABLE))
    }
}

impl Plan {
    pub fn selected_commands(&self) -> Vec<(String, String)> {
        self.commands
            .iter()
            .filter(|c| c.checked)
            .map(|c| (c.path(), c.body.clone()))
            .collect()
    }

    /// Run with the XML parser on the background executor. A broken library
    /// should not block an independent import of just the profiles.
    pub fn check_library(&mut self, file: &Path, base: &Catalog) {
        if self.commands.is_empty() {
            return;
        }
        match Library::saved_command_bodies(file) {
            Ok(saved) => self.saved_commands = saved,
            Err(_) => {
                for command in &mut self.commands {
                    command.checked = false;
                    command.reason = Some(UNREADABLE);
                }
            }
        }
        self.refresh_names(base);
    }

    /// Only checked rows reserve a destination. The server catalog compares
    /// names case-insensitively, the command library uses exact paths.
    pub fn refresh_names(&mut self, base: &Catalog) {
        if !self.xml {
            return;
        }
        let mut servers = BTreeMap::<_, usize>::new();
        for p in &base.profiles {
            servers.insert((p.group.clone(), p.name.to_lowercase()), 1);
        }
        for r in self.rows.iter().filter(|r| r.checked) {
            *servers
                .entry((r.group.clone(), r.name.to_lowercase()))
                .or_default() += 1;
        }
        for r in &mut self.rows {
            let count = servers
                .get(&(r.group.clone(), r.name.to_lowercase()))
                .copied()
                .unwrap_or_default();
            r.report.name_conflict = r.selectable() && count > usize::from(r.checked);
        }

        let mut commands = BTreeMap::<_, usize>::new();
        for c in &mut self.commands {
            if c.reason == Some(UNREADABLE) {
                continue;
            }
            let key = c.path();
            c.reason = self
                .saved_commands
                .get(&key)
                .map(|saved| if saved == &c.body { IDENTICAL } else { TAKEN });
            if c.reason == Some(IDENTICAL) {
                c.checked = false;
            }
            if c.checked {
                *commands.entry(key).or_default() += 1;
            }
        }
        for c in self.commands.iter_mut().filter(|c| c.reason.is_none()) {
            if commands.get(&c.path()).copied().unwrap_or_default() > usize::from(c.checked) {
                c.reason = Some(TAKEN);
            }
        }
    }

    pub fn rename(&mut self, base: &Catalog, entry: Entry, name: &str) -> Result<(), &'static str> {
        let (group, _) = entry.destination(self);
        if !entry.state(self).selectable
            || !catalog::valid_name(name)
            || name.contains(['/', '\\'])
            || matches!(name, "." | "..")
        {
            return Err("legacy.xml.invalid_name");
        }
        match entry {
            Entry::Server(i) => {
                let folded = name.to_lowercase();
                if base
                    .profiles
                    .iter()
                    .any(|p| p.group == group && p.name.to_lowercase() == folded)
                    || self.rows.iter().enumerate().any(|(j, r)| {
                        i != j && r.checked && r.group == group && r.name.to_lowercase() == folded
                    })
                {
                    return Err(TAKEN);
                }
                let row = &mut self.rows[i];
                let profile = row.profile.as_mut().ok_or("legacy.xml.invalid_name")?;
                profile.name = name.to_owned();
                row.name = name.to_owned();
                row.title = format!(
                    "{} · {} · {}",
                    path(&row.group, name),
                    row.protocol,
                    profile.caption()
                );
            }
            Entry::Command(i) => {
                let key = path(group, name);
                if !Library::valid_import_command(&key, &self.commands[i].body) {
                    return Err("legacy.xml.invalid_name");
                }
                if self.saved_commands.contains_key(&key)
                    || self
                        .commands
                        .iter()
                        .enumerate()
                        .any(|(j, c)| i != j && c.checked && c.group == group && c.name == name)
                {
                    return Err(TAKEN);
                }
                self.commands[i].name = name.to_owned();
            }
        }
        entry.set_checked(self, true);
        self.refresh_names(base);
        Ok(())
    }
}
