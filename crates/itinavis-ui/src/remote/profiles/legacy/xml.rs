//! The importer reads the selected export. Profile IDs, local validation,
//! duplicate detection and plugin availability remain host decisions.
use super::{Catalog, Choice, Plan, Plugin, Report, Session, catalog, rules};
use crate::terminal::{Face, Keymap, Logging};
#[path = "../../../../../../sdk/native/import_wire.rs"]
mod wire;
use itinavis_ssh::PortForward;
use itinavis_terminal::Emulation;
use std::{ffi::c_void, io::Read, path::Path};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests_extended;

const INVALID: &str = "legacy.xml.invalid";
type Export = wire::Export<Emulation, PortForward>;

/// # Safety
/// Called synchronously by the native reader with the original context and
/// a result slice that is live and immutable for this call.
unsafe extern "C" fn accept(ctx: *mut c_void, data: *const u8, len: usize) -> u32 {
    if ctx.is_null() || data.is_null() || len == 0 || len > rules::RESULT_LIMIT {
        return rules::INVALID_XML;
    }
    // SAFETY: from_xml supplies the exclusive output slot for the duration of this call.
    let output = unsafe { &mut *ctx.cast::<Option<Export>>() };
    if output.is_some() {
        return rules::INVALID_XML;
    }
    // SAFETY: the plugin owns this bounded slice, which we deserialize into owned values.
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    match std::panic::catch_unwind(|| serde_json::from_slice::<Export>(bytes)) {
        Ok(Ok(export))
            if export.rows.len() <= rules::MAX_SESSIONS
                && export
                    .commands
                    .as_ref()
                    .is_none_or(|c| c.entries.len() <= rules::MAX_COMMANDS)
                && (!export.rows.is_empty()
                    || export
                        .commands
                        .as_ref()
                        .is_some_and(|c| !c.entries.is_empty())) =>
        {
            *output = Some(export);
            rules::SUCCESS
        }
        _ => rules::INVALID_XML,
    }
}

fn settings(
    src: wire::Preferences<Emulation, PortForward>,
    target: &mut catalog::Preferences,
    report: &mut Report,
) {
    target.local_dir = src.local_dir;
    target.terminal_scheme = src.terminal_scheme;
    target.font_family = src.font_family;
    target.font_size = src.font_size;
    target.face = src.face.map(|face| Face {
        weight: face.weight,
        italic: face.italic,
        underline: face.underline,
        strike: face.strike,
    });
    target.keymap = src.keymap.map(|map| Keymap {
        layout: map.layout,
        bindings: map.bindings,
    });
    target.logging = src.logging.map(|mode| match mode {
        wire::Logging::Off => Logging::Off,
        wire::Logging::Raw => Logging::Raw,
        wire::Logging::Text => Logging::Text,
    });
    target.foreground = src.foreground;
    target.background = src.background;
    target.ansi_colors = src.ansi_colors;
    target.emulation = src.emulation;
    target.keepalive_secs = src.keepalive_secs;
    target.connect_timeout_secs = src.connect_timeout_secs;
    target.keepalive_max = src.keepalive_max;
    target.nodelay = src.nodelay;
    target.compression = src.compression;
    target.address_family = src.address_family;
    target.forwards = src.forwards;
    for forward in &mut target.forwards {
        forward.enabled = false;
    }
    target.set_imported_dimensions(src.cols, src.rows, src.scrollback);
    for (key, requested, actual) in [
        ("Cols", src.cols, target.cols),
        ("Rows", src.rows, target.rows),
        ("Scrollback", src.scrollback, target.scrollback),
    ] {
        if requested != actual {
            report.review.insert(key.into());
        }
    }
}

impl Plan {
    pub(super) fn read_xml(path: &Path, base: &Catalog) -> Result<Self, &'static str> {
        let mut bytes = Zeroizing::new(Vec::new());
        std::fs::File::open(path)
            .map_err(|_| INVALID)?
            .take(rules::XML_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        let mut plan = Self::from_xml(&bytes, base)?.filter_plugins(super::blocker);
        plan.refresh_names(base);
        Ok(plan)
    }

    #[cfg(test)]
    fn xml(text: &str, base: &Catalog) -> Result<Self, &'static str> {
        let mut plan = Self::from_xml(text.as_bytes(), base)?;
        plan.refresh_names(base);
        Ok(plan)
    }

    fn from_xml(bytes: &[u8], base: &Catalog) -> Result<Self, &'static str> {
        if bytes.len() > rules::XML_LIMIT {
            return Err(INVALID);
        }
        super::check_format()?;
        // SAFETY: both XML symbols use the SDK's ReadXml signature. Older
        // plugins only provide sessions and explicitly exclude Commands.
        let parse = unsafe {
            itinavis_plugins::native_symbol::<rules::ReadXml>(
                Plugin::Import,
                rules::XML_COMMANDS_SYMBOL,
            )
            .or_else(|| itinavis_plugins::native_symbol(Plugin::Import, rules::XML_SYMBOL))
        }
        .ok_or("plugins.unavailable")?;
        let mut output = None::<Export>;
        let ctx = std::ptr::from_mut(&mut output).cast::<c_void>();
        // SAFETY: neither input nor output is moved or accessed until parse returns.
        match unsafe { parse(bytes.as_ptr(), bytes.len(), ctx, accept) } {
            rules::SUCCESS => (),
            rules::INVALID_GROUP => return Err("server.groups.error"),
            _ => return Err(INVALID),
        }
        let export = output.ok_or(INVALID)?;
        let commands = export.commands.unwrap_or_default();
        let mut plan = Plan {
            xml: true,
            commands: commands
                .entries
                .into_iter()
                .map(super::CommandChoice::from)
                .collect(),
            skipped_commands: commands.skipped,
            excluded: export.excluded,
            unknown_sections: export.unknown_sections,
            ..Default::default()
        };
        let mut draft = base.clone();
        for row in export.rows {
            let wire::Session {
                name,
                group,
                class,
                protocol,
                host,
                username,
                port,
                initial_directory,
                agent,
                prefs,
                report: summary,
            } = row;
            if !catalog::valid_group(&group) {
                return Err("server.groups.error");
            }
            let mut report = Report {
                terminal_profile: summary.terminal_profile,
                profile_font: summary.profile_font,
                also_sftp: summary.also_sftp,
                inherited: summary.inherited,
                external_key: summary.external_key,
                needs_method: summary.needs_method,
                review: summary.review,
                unknown: summary.unknown,
                original_auth: agent.clone(),
                ..Default::default()
            };
            let result = (|| {
                match class {
                    rules::LOCAL => return Err("legacy.review.local_shell"),
                    rules::SSH | rules::SFTP | rules::FTP | rules::FTPS => (),
                    _ => return Err("legacy.unsupported"),
                }
                let mut profile = Session {
                    id: String::new(),
                    name: name.clone(),
                    protocol: protocol.clone(),
                    host,
                    username,
                    port: port.ok_or("ssh.profile.invalid_port")?,
                    initial_directory,
                    s3: None,
                }
                .profile(&group, &draft, class)?;
                profile.agent = agent;
                settings(prefs, &mut profile.prefs, &mut report);
                draft.ensure_group(&group)?;
                draft.profiles.push(profile.clone());
                Ok(profile)
            })();
            let mut title = if group.is_empty() {
                name.clone()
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
            plan.rows.push(Choice {
                report,
                title,
                name,
                group,
                protocol,
                checked: reason.is_none() || reason == Some("legacy.review.method_required"),
                reason,
                profile: result.ok(),
            });
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use itinavis_terminal::Scheme;
    use std::collections::BTreeMap;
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
    fn xml_import_requires_the_native_reader() {
        let result = Plan::xml(EXPORT, &Catalog::default());
        if super::super::enabled(Plugin::Import) {
            assert_eq!(result.unwrap().rows.len(), 3);
        } else {
            assert_eq!(result.err(), Some("plugins.unavailable"));
        }
    }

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
        assert_eq!(plan.rows[4].reason, Some("legacy.unsupported"));
        let imported = plan.apply(&base).unwrap();
        assert_eq!(imported.profiles.len(), 1);
        assert_eq!(
            imported.profiles[0].prefs.mode,
            Some(catalog::Mode::Terminal)
        );
        for row in &plan.rows[1..4] {
            assert!(!row.checked && !row.selectable() && !row.in_scope(true));
            assert_eq!(row.reason, Some("plugins.unavailable"));
            assert!(row.profile.is_none());
        }
        plan.rows[1].checked = true;
        assert_eq!(plan.apply(&base).err(), Some("plugins.unavailable"));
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
        assert_eq!(plan.rows[2].reason, Some("legacy.unsupported"));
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
        let repeated = Plan::xml(EXPORT, &all).unwrap();
        assert!(
            repeated.rows[..2]
                .iter()
                .all(|row| row.report.name_conflict && row.selectable())
        );
        assert_eq!(repeated.apply(&all).unwrap_err(), "legacy.xml.name_taken");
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
        assert_eq!(plan.rows[1].reason, Some("legacy.review.local_shell"));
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
        let publickey = text.replace("publickey,keyboard-interactive,password,other", "publickey");
        let plan = Plan::xml(&publickey, &catalog).unwrap();
        assert_eq!(
            plan.rows[0].profile.as_ref().unwrap().agent.as_deref(),
            Some("ssh_public_auto")
        );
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
            assert_eq!(plan.rows[77].reason, Some("ssh.profile.invalid_host"));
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
        assert!(
            again
                .rows
                .iter()
                .all(|row| !row.checked || row.report.name_conflict)
        );
        assert_eq!(again.apply(&draft).unwrap_err(), "legacy.xml.name_taken");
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
