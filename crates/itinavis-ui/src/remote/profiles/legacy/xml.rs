//! Only direct children of the exported Sessions tree are eligible.
//! Resolve explicit credential references for the user name only. Never
//! import host trust, scripts, or encrypted third-party secret material.
use super::{
    Catalog, Choice, Plan, Plugin, Report, Session, catalog, classify, dispatch, rules, symbol,
    translate,
};
use itinavis_terminal::{Emulation, Scheme};
use std::collections::{BTreeMap, BTreeSet};

mod appearance;
mod behavior;
mod network;
#[cfg(test)]
mod tests_extended;

type Users = BTreeMap<String, Option<String>>;

struct References<'a> {
    users: Users,
    colors: appearance::Colors<'a>,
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
use std::{io::Read, path::Path};
use zeroize::Zeroizing;

const INVALID: &str = "legacy_xml_invalid";
const LIMIT: u64 = 32 * 1024 * 1024;

fn field<'a>(node: Node<'a, '_>, tag: &str, name: &str) -> Option<&'a str> {
    node.children()
        .find(|child| child.has_tag_name(tag) && child.attribute("name") == Some(name))
        .map(|child| child.text().unwrap_or("").trim())
}

impl Plan {
    pub(super) fn read_xml(path: &Path, base: &Catalog) -> Result<Self, &'static str> {
        let mut bytes = Zeroizing::new(Vec::new());
        std::fs::File::open(path)
            .map_err(|_| INVALID)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 > LIMIT {
            return Err(INVALID);
        }
        let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
            if !bytes.len().is_multiple_of(2) {
                return Err(INVALID);
            }
            let decode = if bytes[0] == 0xff {
                u16::from_le_bytes
            } else {
                u16::from_be_bytes
            };
            let units = bytes[2..].as_chunks::<2>().0.iter().copied().map(decode);
            Zeroizing::new(
                char::decode_utf16(units)
                    .collect::<Result<String, _>>()
                    .map_err(|_| INVALID)?,
            )
        } else {
            Zeroizing::new(String::from_utf8(std::mem::take(&mut *bytes)).map_err(|_| INVALID)?)
        };
        Self::xml(text.trim_start_matches('\u{feff}'), base)
            .map(|plan| plan.filter_plugins(super::blocker))
    }

    fn xml(text: &str, base: &Catalog) -> Result<Self, &'static str> {
        super::check_format()?;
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
            .find(|n| n.has_tag_name("key") && n.attribute("name") == Some("Sessions"))
            .ok_or(INVALID)?;
        let mut plan = Plan {
            xml: true,
            ..Default::default()
        };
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
            if matches!(name, "Sessions" | "Credentials") {
                continue;
            }
            if let Some(section) = SECTIONS.iter().find(|k| **k == name) {
                plan.excluded.push(*section);
            } else {
                plan.unknown_sections += 1;
            }
        }
        let references = References {
            users: credentials(root),
            colors: appearance::Colors::read(root),
        };
        plan.xml_folder(sessions, "", &mut base.clone(), 0, &references)?;
        if plan.rows.is_empty() {
            return Err(INVALID);
        }
        Ok(plan)
    }

    fn xml_folder(
        &mut self,
        folder: Node<'_, '_>,
        group: &str,
        draft: &mut Catalog,
        depth: usize,
        references: &References<'_>,
    ) -> Result<(), &'static str> {
        if depth > 32 {
            return Err(INVALID);
        }
        for node in folder.children().filter(|n| n.has_tag_name("key")) {
            let name = node.attribute("name").unwrap_or("").trim();
            let hostname = field(node, "string", "Hostname");
            if hostname.is_none()
                && field(node, "string", "Protocol Name").is_none()
                && field(node, "string", "Transfer Protocol Name").is_none()
                && field(node, "dword", "Is Session") != Some("1")
            {
                if name.is_empty() || name.contains('/') || matches!(name, "." | "..") {
                    return Err("server_group_error");
                }
                let next = if group.is_empty() {
                    name.to_owned()
                } else {
                    format!("{group}/{name}")
                };
                if !catalog::valid_group(&next) {
                    return Err("server_group_error");
                }
                self.xml_folder(node, &next, draft, depth + 1, references)?;
                continue;
            };
            if self.rows.len() >= 4096 {
                return Err(INVALID);
            }
            let host = hostname.unwrap_or("");
            let terminal = field(node, "string", "Protocol Name").unwrap_or("");
            let mut report = Report::default();
            report.inspect(node);
            let mut username = field(node, "string", "Username").unwrap_or("");
            if let Some(title) = field(node, "string", "Credential Title").filter(|s| !s.is_empty())
            {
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
            let choice = dispatch(
                Plugin::Import,
                rules::CHOOSE,
                rules::pair(classify(terminal), transfer),
            )
            .map_err(|_| "plugin_unavailable")?;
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
            let result = (|| {
                if protocol.is_empty() {
                    if class == rules::LOCAL {
                        return Err("legacy_local_shell");
                    }
                    return Err("legacy_unsupported");
                }
                if draft
                    .profiles
                    .iter()
                    .any(|p| p.group == group && p.name.to_lowercase() == name.to_lowercase())
                {
                    return Err("legacy_duplicate");
                }
                let ftp = matches!(class, rules::FTP | rules::FTPS);
                let port = if ftp {
                    field(node, "dword", "[FTP] Port")
                        .or_else(|| field(node, "dword", "FTP Port"))
                        .unwrap_or("21")
                } else {
                    field(node, "dword", "[SSH2] Port").unwrap_or("22")
                };
                let port = port
                    .parse::<u16>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("ssh_invalid_port")?;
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
                let mut profile = Session {
                    id: String::new(),
                    name: name.into(),
                    protocol: protocol.into(),
                    host: host.into(),
                    username: username.to_owned(),
                    port,
                    initial_directory,
                    s3: None,
                }
                .profile(group, draft, class)?;
                for key in [
                    "Sftp Tab Local Directory V2",
                    "Initial Local Directory V2",
                    "Linux Initial Local Directory V2",
                ] {
                    if let Some(path) = field(node, "string", key).and_then(local_directory) {
                        profile.prefs.local_dir = Some(path);
                        report.review.remove(key);
                        break;
                    }
                }
                if !ftp {
                    let number =
                        |key| field(node, "dword", key).and_then(|s| s.parse::<u32>().ok());
                    profile.prefs.set_imported_dimensions(
                        number("Cols"),
                        number("Rows"),
                        number("Scrollback"),
                    );
                    for (name, actual) in [
                        ("Cols", profile.prefs.cols),
                        ("Rows", profile.prefs.rows),
                        ("Scrollback", profile.prefs.scrollback),
                    ] {
                        if field(node, "dword", name)
                            .is_some_and(|s| s.parse::<u32>().is_err() || number(name) != actual)
                        {
                            report.review.insert(name.into());
                        }
                    }
                    if let Some(term) = field(node, "string", "Emulation").filter(|s| !s.is_empty())
                    {
                        profile.prefs.emulation = if term.eq_ignore_ascii_case("xterm")
                            && number("Enable Xterm-256color") == Some(1)
                        {
                            Some(Emulation::Xterm256)
                        } else {
                            Emulation::ALL
                                .into_iter()
                                .find(|e| e.term().eq_ignore_ascii_case(term))
                        };
                        if profile.prefs.emulation.is_none() {
                            report.review.insert("Emulation".into());
                        }
                    }
                    appearance::font(node, &mut profile.prefs, &mut report);
                    behavior::apply(node, &mut profile.prefs, &mut report);
                    references
                        .colors
                        .apply(node, &mut profile.prefs, &mut report);
                    network::apply(node, &mut profile.prefs, &mut report);
                    if let Some(methods) = field(node, "string", "SSH2 Authentications V2") {
                        profile.agent = auth_method(methods).map(str::to_owned);
                        report.needs_method = !methods.is_empty() && profile.agent.is_none();
                        if profile.agent.is_some() && methods.split(',').count() <= 3 {
                            report.review.remove("SSH2 Authentications V2");
                        }
                    }
                    if number("Use Global Public Key") == Some(1)
                        || field(node, "string", "Identity Filename V2")
                            .is_some_and(|s| !s.is_empty())
                    {
                        report.external_key = true;
                    }
                    report.original_auth = profile.agent.clone();
                }
                draft.ensure_group(group)?;
                draft.profiles.push(profile.clone());
                Ok(profile)
            })();
            let mut title = if group.is_empty() {
                name.to_owned()
            } else {
                format!("{group}/{name}")
            };
            if let Ok(p) = &result {
                title.push_str(&format!(" · {protocol} · {}", p.caption()));
            }
            let reason = match &result {
                Ok(profile) => report.issue(profile),
                Err(reason) => Some(*reason),
            };
            self.rows.push(Choice {
                report,
                title,
                name: name.to_owned(),
                group: group.to_owned(),
                protocol: if protocol.is_empty() {
                    terminal.to_owned()
                } else {
                    protocol.to_owned()
                },
                checked: reason.is_none() || reason == Some("legacy_method_required"),
                reason,
                profile: result.ok(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXPORT: &str = r#"<VanDyke version="1"><key name="Sessions"><key name="Проект"><key name="Primary &amp; backup">
    <dword name="[SSH2] Port">2222</dword><string name="Hostname">example.test</string><string name="Username">test</string>
    <string name="Protocol Name">SSH2</string><string name="Transfer Protocol Name">SFTP</string>
    <string name="Initial Directory">/home/test</string><binary name="Password">DO_NOT_IMPORT</binary>
    <string name="Identity Filename">DO_NOT_IMPORT</string><string name="Logon Script">DO_NOT_IMPORT</string>
    </key><key name="Files"><string name="Hostname">files.test</string><string name="Username">user</string>
    <string name="Transfer Protocol Name">SFTP</string></key><key name="Legacy"><string name="Protocol Name">Telnet</string>
    <string name="Hostname">old.test</string></key></key></key>
    <key name="Other"><key name="Ignored"><string name="Hostname">DO_NOT_IMPORT</string></key></key></VanDyke>"#;

    #[test]
    fn missing_plugins_exclude_only_affected_sessions_and_explain_every_skip() {
        let base = Catalog::default();
        let source = EXPORT.replace(
            r#"<key name="Legacy">"#,
            r#"<key name="Ftp"><string name="Hostname">ftp.test</string><string name="Username">user</string><string name="Protocol Name">FTP</string></key>
            <key name="Ftps"><string name="Hostname">ftps.test</string><string name="Username">user</string><string name="Transfer Protocol Name">FTPS</string></key>
            <key name="Legacy">"#,
        );
        let mut plan = Plan::xml(&source, &base)
            .unwrap()
            .filter_plugins(|p| (!matches!(p, Plugin::Ssh | Plugin::Terminal)).then_some(p.id()));
        assert_eq!(
            plan.skipped_plugins(),
            BTreeMap::from([("ftp", 2), ("sftp", 1)])
        );
        assert_eq!(plan.rows[4].reason, Some("legacy_unsupported"));
        let imported = plan.apply(&base).unwrap();
        assert_eq!(imported.profiles.len(), 1);
        assert_eq!(
            imported.profiles[0].prefs.mode,
            Some(catalog::Mode::Terminal)
        );
        for row in &plan.rows[1..4] {
            assert!(!row.checked && !row.selectable() && !row.in_scope(true));
            assert_eq!(row.reason, Some("plugin_unavailable"));
            assert!(row.profile.is_none());
        }
        plan.rows[1].checked = true;
        assert_eq!(plan.apply(&base).err(), Some("plugin_unavailable"));
    }

    #[test]
    fn paired_session_uses_sftp_without_a_terminal_and_names_a_missing_transport() {
        let base = Catalog::default();
        let plan = Plan::xml(EXPORT, &base)
            .unwrap()
            .filter_plugins(|p| (p == Plugin::Terminal).then_some("terminal"));
        let imported = plan.apply(&base).unwrap();
        assert_eq!(imported.profiles.len(), 2);
        assert!(
            imported
                .profiles
                .iter()
                .all(|p| p.prefs.mode == Some(catalog::Mode::Files))
        );
        assert_eq!(plan.rows[0].protocol, "SFTP");
        let plan = Plan::xml(EXPORT, &base)
            .unwrap()
            .filter_plugins(|p| matches!(p, Plugin::Ssh | Plugin::Sftp).then_some("ssh"));
        assert_eq!(plan.skipped_plugins(), BTreeMap::from([("ssh", 2)]));
        assert!(plan.apply(&base).unwrap().profiles.is_empty());
        let terminal_only = EXPORT.replacen(
            r#"<string name="Transfer Protocol Name">SFTP</string>"#,
            "",
            1,
        );
        let plan = Plan::xml(&terminal_only, &base)
            .unwrap()
            .filter_plugins(|p| (p == Plugin::Terminal).then_some("terminal"));
        assert_eq!(plan.skipped_plugins(), BTreeMap::from([("terminal", 1)]));
    }

    #[test]
    fn xml_preview_is_scoped_selective_and_repeatable() {
        let base = Catalog::default();
        let mut plan = Plan::xml(EXPORT, &base).unwrap();
        assert_eq!(plan.rows.len(), 3);
        assert_eq!(plan.rows[2].reason, Some("legacy_unsupported"));
        let all = plan.apply(&base).unwrap();
        assert_eq!(all.profiles.len(), 2);
        let one = &all.profiles[0];
        assert_eq!(one.name, "Primary & backup");
        assert_eq!(one.group, "Проект");
        assert_eq!(one.port, 2222);
        assert_eq!(one.prefs.remote_dir.as_deref(), Some("/home/test"));
        assert_eq!(one.prefs.mode, Some(catalog::Mode::Terminal));
        assert_eq!(all.profiles[1].prefs.mode, Some(catalog::Mode::Files));
        assert!(
            !serde_json::to_string(&all)
                .unwrap()
                .contains("DO_NOT_IMPORT")
        );
        plan.rows[0].checked = false;
        assert_eq!(plan.apply(&base).unwrap().profiles.len(), 1);
        assert!(
            Plan::xml(EXPORT, &all)
                .unwrap()
                .rows
                .iter()
                .all(|row| !row.checked)
        );
        assert!(Plan::xml(&format!("<!DOCTYPE VanDyke>{EXPORT}"), &base).is_err());
        assert!(Plan::xml("<VanDyke/>", &base).is_err());
    }

    #[test]
    fn missing_login_keeps_a_portable_profile_and_resolves_os_user_at_connection() {
        let base = Catalog::default();
        let plan = Plan::xml(&EXPORT.replace(">test</string>", "></string>"), &base).unwrap();
        let draft = plan.apply(&base).unwrap();
        assert_eq!(draft.profiles.len(), 2);
        let first = &draft.profiles[0];
        assert!(first.user.is_empty());
        assert_eq!(
            first.options(String::new()).user,
            crate::remote::profiles::system_user()
        );
        assert_eq!(draft.profiles[1].user, "user");
        assert_eq!(draft.profiles[1].options(String::new()).user, "user");
    }

    #[test]
    fn credentials_and_terminal_settings_resolve_without_consuming_secrets() {
        let text = r#"<VanDyke>
        <key name="Credentials"><key name="42"><string name="Credential Title">Work</string><string name="Username">named-user</string><binary name="Password V2">PRIVATE</binary></key></key>
        <key name="Sessions"><key name="Demo">
        <string name="Hostname">test.invalid</string><string name="Protocol Name">SSH2</string><string name="Credential Title">Work</string>
        <string name="Emulation">Xterm</string><dword name="Enable Xterm-256color">1</dword>
        <dword name="Cols">120</dword><dword name="Rows">44</dword><dword name="Scrollback">5000</dword>
        <string name="Color Scheme">Solarized Dark</string>
        <string name="Last Directory">/home/work</string>
        <string name="Sftp Tab Remote Directory">/home/data</string>
        <string name="SSH2 Authentications V2">publickey,keyboard-interactive,password,other</string>
        <string name="Identity Filename V2">PRIVATE</string>
        <string name="Login Script V3">PRIVATE</string>
        </key><key name="Here"><string name="Protocol Name">Local Shell</string></key></key></VanDyke>"#;
        let catalog = Catalog::default();
        let plan = Plan::xml(text, &catalog).unwrap();
        let row = &plan.rows[0];
        let p = row.profile.as_ref().unwrap();
        assert_eq!(p.user, "named-user");
        assert!(row.report.inherited && row.report.external_key);
        assert!(row.report.review.contains("Login Script V3"));
        assert_eq!(p.prefs.emulation, Some(Emulation::Xterm256));
        assert_eq!(p.prefs.scheme(), Some(Scheme::SolarizedDark));
        assert_eq!(
            (p.prefs.cols, p.prefs.rows, p.prefs.scrollback),
            (Some(120), Some(44), Some(5000))
        );
        assert_eq!(p.prefs.remote_dir.as_deref(), Some("/home/data"));
        assert_eq!(p.agent.as_deref(), Some("ssh_prompts_auto"));
        assert_eq!(plan.rows[1].reason, Some("legacy_local_shell"));
        assert!(
            !serde_json::to_string(&plan.apply(&catalog).unwrap())
                .unwrap()
                .contains("PRIVATE")
        );
        let ambiguous = text.replace(
            "<key name=\"42\">",
            r#"<key name="Work"><string name="Username">wrong</string></key><key name="42">"#,
        );
        assert!(
            Plan::xml(&ambiguous, &catalog).unwrap().rows[0]
                .profile
                .as_ref()
                .unwrap()
                .user
                .is_empty()
        );
        let explicit = text.replace(
            "<key name=\"Demo\">",
            r#"<key name="Demo"><string name="Username">override</string>"#,
        );
        assert_eq!(
            Plan::xml(&explicit, &catalog).unwrap().rows[0]
                .profile
                .as_ref()
                .unwrap()
                .user,
            "override"
        );
        assert_eq!(auth_method("publickey"), Some("ssh_public_auto"));
    }

    #[test]
    fn utf16_preserves_folders_and_accounts_for_all_sessions() {
        let mut xml = String::from(r#"<VanDyke><key name="Credentials">"#);
        for id in 0..3 {
            xml.push_str(&format!(
                r#"<key name="ref{id}"><string name="Username">user{id}</string></key>"#
            ));
        }
        xml.push_str(r#"</key><key name="Sessions"><key name="Отдел">"#);
        for id in 0..75 {
            let login = if id < 5 {
                format!(r#"<string name="Credential Title">ref{id}</string>"#)
            } else {
                r#"<string name="Username">known</string>"#.into()
            };
            xml.push_str(&format!(r#"<key name="server{id}"><string name="Protocol Name">SSH2</string><string name="Hostname">server{id}.test</string>{login}<dword name="Scrollback">99999</dword><dword name="Cols">invalid</dword><string name="SSH2 Authentications V2">publickey</string></key>"#));
        }
        xml.push_str(r#"</key><key name="Local"><string name="Protocol Name">Local Shell</string></key><key name="Local2"><string name="Protocol Name">Local Shell</string></key><key name="No address"><string name="Protocol Name">SSH2</string><string name="Hostname"/></key></key></VanDyke>"#);
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("export.xml");
        for encode in [u16::to_le_bytes, u16::to_be_bytes] {
            let bytes = std::iter::once(0xfeff)
                .chain(xml.encode_utf16())
                .flat_map(encode)
                .collect::<Vec<_>>();
            std::fs::write(&file, bytes).unwrap();
            let base = Catalog::default();
            let plan = Plan::read_xml(&file, &base).unwrap();
            assert_eq!(plan.rows.len(), 78);
            assert_eq!(plan.rows.iter().filter(|r| r.report.inherited).count(), 3);
            assert_eq!(
                plan.rows
                    .iter()
                    .filter(|r| r.profile.as_ref().is_some_and(|p| p.user.is_empty()))
                    .count(),
                2
            );
            assert_eq!(plan.rows.iter().filter(|r| r.checked).count(), 75);
            assert!(plan.rows[0].report.review.contains("Scrollback"));
            assert!(plan.rows[0].report.review.contains("Cols"));
            assert_eq!(plan.rows[77].reason, Some("ssh_invalid_host"));
            let applied = plan.apply(&base).unwrap();
            assert_eq!(applied.profiles.len(), 75);
            assert_eq!(applied.profiles[0].group, "Отдел");
            assert!(
                applied
                    .profiles
                    .iter()
                    .all(|p| p.prefs.scrollback == Some(10_000))
            );
        }
    }

    #[test]
    #[ignore = "Read-only preview of an explicitly selected XML export"]
    fn preview_external_xml() {
        let file = std::env::var_os("ITINAVIS_TEST_SESSION_EXPORT").unwrap();
        let base = Catalog::default();
        let plan = Plan::read_xml(Path::new(&file), &base).unwrap();
        let draft = plan.apply(&base).unwrap();
        assert!(draft.profiles.iter().all(|p| p.private_key.is_empty()));
        assert!(!draft.profiles.is_empty());
        let again = Plan::read_xml(Path::new(&file), &draft).unwrap();
        assert!(again.rows.iter().all(|row| !row.checked));
        eprintln!(
            "profiles={} groups={} skipped={}",
            draft.profiles.len(),
            draft.groups.len(),
            plan.rows.len() - draft.profiles.len()
        );
        let mut skipped = std::collections::BTreeMap::new();
        for row in &plan.rows {
            if let Some(reason) = row.reason {
                *skipped.entry(reason).or_insert(0) += 1;
            }
        }
        eprintln!("validation={skipped:?}");
        let prefs = || draft.profiles.iter().map(|p| &p.prefs);
        let summary = plan.summary();
        eprintln!(
            "selected={} unresolved={} unmapped_fields={} styles={} keyboard={} logging={} compression={}",
            summary.ready + summary.attention,
            summary.attention,
            summary.fields.len(),
            prefs().filter(|p| p.face.is_some()).count(),
            prefs().filter(|p| p.keymap.is_some()).count(),
            prefs().filter(|p| p.logging.is_some()).count(),
            prefs().filter(|p| p.compression.is_some()).count(),
        );
        assert!(prefs().flat_map(|p| &p.forwards).all(|rule| !rule.enabled));
        eprintln!(
            "fonts={} custom_colors={} ansi={} keepalive={} disabled_forwards={}",
            prefs().filter(|p| p.font_family.is_some()).count(),
            prefs()
                .filter(|p| p.foreground.is_some() && p.background.is_some())
                .count(),
            prefs().filter(|p| p.ansi_colors.is_some()).count(),
            prefs().filter(|p| p.keepalive_secs.is_some()).count(),
            prefs().map(|p| p.forwards.len()).sum::<usize>(),
        );
        eprintln!(
            "using_os_login={}",
            draft
                .profiles
                .iter()
                .filter(|p| p.storage.is_none() && p.user.is_empty())
                .count()
        );
    }
}
