//! Only direct children of the exported Sessions tree are eligible.
//! Resolve explicit credential references for the user name only. Never
//! import host trust, scripts, or encrypted third-party secret material.
use crate::{
    format as rules, policy,
    sdk::symbol,
    wire::{self, Report},
};
use itinavis_ssh_api::PortForward;
use itinavis_terminal::{Emulation, Scheme};
use std::collections::{BTreeMap, BTreeSet};

mod appearance;
mod behavior;
mod commands;
mod network;

type Preferences = wire::Preferences<Emulation, PortForward>;
type Export = wire::Export<Emulation, PortForward>;

fn translate(op: u32, value: &str) -> u64 {
    policy::translate(op, value.as_bytes())
}

fn classify(value: &str) -> u64 {
    translate(rules::PROTOCOL, value)
}

type Users = BTreeMap<String, Option<String>>;

struct References<'a> {
    users: Users,
    colors: appearance::Colors<'a>,
    profiles: BTreeMap<&'a str, Option<Node<'a, 'a>>>,
}

fn credentials(root: Node<'_, '_>) -> Users {
    let mut users = Users::new();
    if let Some(folder) = root
        .children()
        .find(|n| n.has_tag_name("key") && n.attribute("name") == Some("Credentials"))
    {
        for node in folder.children().filter(|n| n.has_tag_name("key")) {
            let aliases = BTreeSet::from([
                node.attribute("name").unwrap_or("").trim(),
                field(node, "string", "Credential Title").unwrap_or(""),
            ]);
            let user = field(node, "string", "Username")
                .filter(|u| !u.is_empty() && !u.contains(char::is_control));
            for alias in aliases.into_iter().filter(|a| !a.is_empty()) {
                users
                    .entry(alias.to_owned())
                    .and_modify(|v| *v = None)
                    .or_insert_with(|| user.map(str::to_string));
            }
        }
    }
    users
}

fn scheme(s: &str) -> Option<&'static str> {
    let result = translate(rules::COLOR, s);
    Scheme::ALL
        .into_iter()
        .map(Scheme::key)
        .find(|key| symbol(key) == result)
}

fn auth_method(value: &str) -> Option<&'static str> {
    let result = translate(rules::AUTH, value);
    [
        "ssh_public_auto",
        "ssh_prompts_auto",
        "ssh_only_password",
        "ssh_interactive",
        "ssh_only_name",
    ]
    .into_iter()
    .find(|key| symbol(key) == result)
}

fn local_directory(path: &str) -> Option<String> {
    // Do not expand variables, network shares or shell expressions from arbitrary exports.
    if path.contains(char::is_control)
        || path.starts_with("//")
        || path.starts_with(r"\\")
        || path.contains(['$', '%'])
        || !Path::new(path).is_absolute()
    {
        return None;
    }
    Some(path.to_owned())
}

fn remote_directory(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains(['\\', '?', '#'])
        && !path.contains(char::is_control)
        && !path.split('/').any(|p| matches!(p, "." | ".."))
}

impl Report {
    fn inspect(&mut self, node: Node<'_, '_>) {
        for child in node.children().filter(|n| n.is_element()) {
            let Some(name) = child.attribute("name") else {
                continue;
            };
            if name.len() > 96 || name.contains(char::is_control) {
                self.unknown += 1;
                continue;
            }
            if child.text().is_none_or(|v| v.trim().is_empty())
                && !child.children().any(|n| n.is_element())
            {
                continue;
            }
            // Names only. Never retain script text, private paths or credential blobs.
            if translate(rules::HANDLED, name) != 1 {
                self.review.insert(name.to_owned());
            }
        }
    }
}

use roxmltree::{Document, Node, ParsingOptions};
use std::path::Path;

const INVALID: u32 = rules::INVALID_XML;

fn field<'a>(node: Node<'a, '_>, tag: &str, name: &str) -> Option<&'a str> {
    node.children()
        .find(|child| child.has_tag_name(tag) && child.attribute("name") == Some(name))
        .map(|child| child.text().unwrap_or("").trim())
}

pub(super) fn parse(text: &str, include_commands: bool) -> Result<Export, u32> {
    let document = Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 750_000,
            ..Default::default()
        },
    )
    .map_err(|_| INVALID)?;
    let root = document.root_element();
    if !root.has_tag_name("VanDyke") {
        return Err(INVALID);
    }
    let sessions = root
        .children()
        .find(|n| n.has_tag_name("key") && n.attribute("name") == Some("Sessions"));
    let mut plan = Export::default();
    if include_commands {
        plan.commands = commands::read(root);
    }
    const SECTIONS: [&str; 10] = [
        "Security",
        "Global",
        "ButtonBarV5",
        "Commands",
        "SCRTMenuToolbarV3",
        "SFXMenuToolbarV3",
        "SSH2",
        "FileTypes",
        "Files",
        "License",
    ];
    for node in root.children().filter(|n| n.is_element()) {
        let name = node.attribute("name").unwrap_or("");
        if matches!(name, "Sessions" | "Credentials" | "Terminal Profiles")
            || name == "Commands" && plan.commands.is_some()
        {
            continue;
        }
        if let Some(section) = SECTIONS.iter().find(|k| **k == name) {
            plan.excluded.push((*section).to_owned());
        } else {
            plan.unknown_sections += 1;
        }
    }
    let mut profiles = BTreeMap::new();
    for folder in root
        .children()
        .filter(|n| n.has_tag_name("key") && n.attribute("name") == Some("Terminal Profiles"))
    {
        for node in folder.children().filter(|n| n.has_tag_name("key")) {
            if let Some(name) = node.attribute("name") {
                profiles
                    .entry(name)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(node));
            }
        }
    }
    let references = References {
        profiles,
        users: credentials(root),
        colors: appearance::Colors::read(root),
    };

    if let Some(sessions) = sessions {
        let mut budget = rules::RESULT_LIMIT;
        folder_rows(
            &mut plan,
            sessions,
            &mut String::new(),
            0,
            &references,
            &mut budget,
        )?;
    }
    if plan.rows.is_empty() && plan.commands.as_ref().is_none_or(|c| c.entries.is_empty()) {
        return Err(INVALID);
    }
    Ok(plan)
}

fn folder_rows(
    plan: &mut Export,
    folder: Node<'_, '_>,
    group: &mut String,
    depth: usize,
    references: &References<'_>,
    budget: &mut usize,
) -> Result<(), u32> {
    for node in folder.children().filter(|n| n.has_tag_name("key")) {
        let name = node.attribute("name").unwrap_or("").trim();
        let hostname = field(node, "string", "Hostname");
        if hostname.is_none()
            && field(node, "string", "Protocol Name").is_none()
            && field(node, "string", "Transfer Protocol Name").is_none()
            && field(node, "dword", "Is Session") != Some("1")
        {
            if name.is_empty()
                || name.contains('/')
                || matches!(name, "." | "..")
                || name.contains(char::is_control)
                || depth >= 32
            {
                return Err(rules::INVALID_GROUP);
            }
            // Reuse the path while descending. A long parent name should
            // occupy memory only once, regardless of the nesting depth.
            let parent = group.len();
            if parent != 0 {
                group.push('/');
            }
            group.push_str(name);
            folder_rows(plan, node, group, depth + 1, references, budget)?;
            group.truncate(parent);
            continue;
        };
        if plan.rows.len() >= rules::MAX_SESSIONS {
            return Err(INVALID);
        }
        let host = hostname.unwrap_or("");
        let terminal = field(node, "string", "Protocol Name").unwrap_or("");
        let mut report = Report::default();
        report.inspect(node);
        let mut username = field(node, "string", "Username").unwrap_or("");
        if let Some(title) = field(node, "string", "Credential Title").filter(|s| !s.is_empty()) {
            match references.users.get(title).and_then(|u| u.as_deref()) {
                Some(user) if username.is_empty() => {
                    username = user;
                    report.inherited = true;
                }
                Some(user) if username == user => {}
                _ => {
                    report.review.insert("Credential Title".into());
                }
            }
        }
        let files = field(node, "string", "Transfer Protocol Name").unwrap_or("");
        let transfer = classify(files);
        let choice = policy::route(rules::CHOOSE, rules::pair(classify(terminal), transfer));
        let class = choice & !rules::REVIEW_TRANSFER;
        report.also_sftp = class == rules::SSH && transfer == rules::SFTP;
        let protocol = match class {
            rules::SSH => "SSH2",
            rules::SFTP => "SFTP",
            rules::FTP => "FTP",
            rules::FTPS => "FTPS",
            _ => "",
        };
        if choice & rules::REVIEW_TRANSFER != 0 {
            report.review.insert("Transfer Protocol Name".into());
        }

        // An unusually long group path or inherited user can be repeated in
        // thousands of sessions. Bound the total before allocating those copies.
        *budget = budget
            .checked_sub(group.len() + username.len())
            .ok_or(INVALID)?;
        let ftp = matches!(class, rules::FTP | rules::FTPS);
        let port = if ftp {
            field(node, "dword", "[FTP] Port")
                .or_else(|| field(node, "dword", "FTP Port"))
                .unwrap_or("21")
        } else {
            field(node, "dword", "[SSH2] Port").unwrap_or("22")
        };
        let port = port.parse::<u16>().ok().filter(|n| *n > 0);
        let mut initial_directory = None;
        for key in [
            "Sftp Tab Remote Directory",
            "Initial Directory",
            "Last Directory",
        ] {
            if let Some(path) = field(node, "string", key).filter(|s| !s.is_empty()) {
                if initial_directory.is_none() && remote_directory(path) {
                    initial_directory = Some(path.to_owned());
                    report.review.remove(key);
                } else {
                    report.review.insert(key.into());
                }
            }
        }

        let mut prefs = Preferences::default();
        let mut agent = None;
        for key in [
            "Sftp Tab Local Directory V2",
            "Initial Local Directory V2",
            "Linux Initial Local Directory V2",
        ] {
            if let Some(path) = field(node, "string", key).and_then(local_directory) {
                prefs.local_dir = Some(path);
                report.review.remove(key);
                break;
            }
        }
        if !ftp {
            let number = |key| field(node, "dword", key).and_then(|s| s.parse::<u32>().ok());
            prefs.cols = number("Cols");
            prefs.rows = number("Rows");
            prefs.scrollback = number("Scrollback");
            for key in ["Cols", "Rows", "Scrollback"] {
                if field(node, "dword", key).is_some() && number(key).is_none() {
                    report.review.insert(key.into());
                }
            }
            if let Some(term) = field(node, "string", "Emulation").filter(|s| !s.is_empty()) {
                prefs.emulation = if term.eq_ignore_ascii_case("xterm")
                    && number("Enable Xterm-256color") == Some(1)
                {
                    Some(Emulation::Xterm256)
                } else {
                    Emulation::ALL
                        .into_iter()
                        .find(|e| e.term().eq_ignore_ascii_case(term))
                };
                if prefs.emulation.is_none() {
                    report.review.insert("Emulation".into());
                }
            }
            let explicit = field(node, "string", "Terminal Profile").filter(|s| !s.is_empty());
            let named = explicit.and_then(|name| references.profiles.get(name).copied().flatten());
            let source = named.unwrap_or(node);
            appearance::font(source, &mut prefs, &mut report);
            behavior::apply(node, &mut prefs, &mut report);
            references.colors.apply(source, &mut prefs, &mut report);
            // Never infer a profile by comparing font or palette values.
            let name = if named.is_some() {
                report.profile_font = true;
                report.review.remove("Terminal Profile");
                explicit
            } else if explicit.is_none()
                && prefs.foreground.is_some()
                && !report.review.contains("Color Scheme")
            {
                field(node, "string", "Color Scheme")
            } else {
                None
            };
            report.terminal_profile = name
                .filter(|s| {
                    !s.is_empty() && s.chars().count() <= 80 && !s.contains(char::is_control)
                })
                .map(str::to_owned);
            network::apply(node, &mut prefs, &mut report);
            if let Some(methods) = field(node, "string", "SSH2 Authentications V2") {
                agent = auth_method(methods).map(str::to_owned);
                report.needs_method = !methods.is_empty() && agent.is_none();
                if agent.is_some() && methods.split(',').count() <= 3 {
                    report.review.remove("SSH2 Authentications V2");
                }
            }
            if number("Use Global Public Key") == Some(1)
                || field(node, "string", "Identity Filename V2").is_some_and(|s| !s.is_empty())
            {
                report.external_key = true;
            }
        }
        plan.rows.push(wire::Session {
            name: name.into(),
            group: group.clone(),
            class,
            host: host.into(),
            protocol: if protocol.is_empty() {
                terminal.into()
            } else {
                protocol.into()
            },
            port,
            username: username.into(),
            initial_directory,
            agent,
            prefs,
            report,
        });
    }
    Ok(())
}
