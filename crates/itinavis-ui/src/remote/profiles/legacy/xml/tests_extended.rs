use super::super::options::Part;
use super::{Catalog, Plan};
use crate::terminal::{Face, Logging};

fn read(global: &str, session: &str) -> Plan {
    let source = format!(
        r#"<VanDyke><key name="Global">{global}</key>
        <key name="Sessions"><key name="Demo">
        <string name="Hostname">demo.invalid</string><string name="Protocol Name">SSH2</string>
        {session}</key></key></VanDyke>"#
    );
    Plan::xml(&source, &Catalog::default()).unwrap()
}

fn hex(data: &[u8]) -> String {
    data.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn named_appearance_is_shared_only_by_explicit_references() {
    let mut font = [0; 96];
    font[..4].copy_from_slice(&(-21_i32).to_le_bytes());
    font[16..20].copy_from_slice(&400_i32.to_le_bytes());
    font[28] = b'M';
    let manual = format!(r#"<binary name="Normal Font v2">{}</binary>"#, hex(&font));
    let source = format!(
        r#"<VanDyke>
        <key name="Terminal Profiles"><key name="Build">{manual}</key></key>
        <key name="Sessions">
        <key name="One"><string name="Hostname">a.test</string><string name="Protocol Name">SSH2</string><string name="Terminal Profile">Build</string></key>
        <key name="Two"><string name="Hostname">b.test</string><string name="Protocol Name">SSH2</string><string name="Terminal Profile">Build</string></key>
        <key name="Three"><string name="Hostname">c.test</string><string name="Protocol Name">SSH2</string>{manual}</key>
        </key></VanDyke>"#
    );
    let base = Catalog::default();
    let mut plan = Plan::xml(&source, &base).unwrap();
    let mut settings = crate::settings::Settings::default();
    let mut next = plan.apply(&base).unwrap();
    plan.link_designs(&mut next.profiles, &mut settings);
    assert_eq!(settings.terminal_profiles.len(), 1);
    let body = serde_json::to_string(&next).unwrap();
    let next: Catalog = serde_json::from_str(&body).unwrap();
    for server in &next.profiles[..2] {
        assert_eq!(server.prefs.terminal_profile.as_deref(), Some("Build"));
        assert_eq!(server.prefs.font_size, None);
        assert_eq!(server.prefs.design(&settings).size, 21);
    }
    let individual = &next.profiles[2].prefs;
    assert_eq!(individual.terminal_profile, None);
    assert_eq!(individual.font_size, Some(21));
    settings
        .terminal_profiles
        .get_mut("Build")
        .unwrap()
        .as_mut()
        .unwrap()
        .size = 18;
    assert_eq!(next.profiles[0].prefs.design(&settings).size, 18);
    assert_eq!(individual.design(&settings).size, 21);
    let mut conflict = plan.apply(&base).unwrap();
    plan.link_designs(&mut conflict.profiles, &mut settings);
    assert_eq!(
        conflict.profiles[0].prefs.terminal_profile.as_deref(),
        Some("Build (2)")
    );
    assert_eq!(settings.terminal_profiles.len(), 2);
    plan.rows[0].checked = false;
    plan.rows[1]
        .report
        .omitted
        .extend([Part::Font, Part::Size, Part::Face]);
    let mut selected = plan.apply(&base).unwrap();
    settings.terminal_profiles.clear();
    plan.link_designs(&mut selected.profiles, &mut settings);
    assert!(settings.terminal_profiles.is_empty());
    assert!(
        selected
            .profiles
            .iter()
            .all(|p| p.prefs.terminal_profile.is_none())
    );
    plan.rows[1].report.omitted.remove(&Part::Size);
    let mut partial = plan.apply(&base).unwrap();
    plan.link_designs(&mut partial.profiles, &mut settings);
    let prefs = &partial.profiles[0].prefs;
    assert!(settings.terminal_profiles.is_empty());
    assert!(
        prefs.terminal_profile.is_none() && prefs.font_family.is_none() && prefs.face.is_none()
    );
    assert_eq!(prefs.font_size, Some(21));
}

#[test]
fn normal_font_and_named_palette_are_resolved_without_changing_shared_defaults() {
    let mut font = [0; 96];
    font[..4].copy_from_slice(&(-17_i32).to_le_bytes());
    font[16..20].copy_from_slice(&700_i32.to_le_bytes());
    font[20..23].copy_from_slice(&[1, 1, 1]);
    for (slot, unit) in font[28..]
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip("Моно".encode_utf16())
    {
        slot.copy_from_slice(&unit.to_le_bytes());
    }
    let columns = (0..16)
        .map(|i| format!("{i:02X}456700"))
        .collect::<Vec<_>>()
        .join(",");
    let global = format!(
        r#"<array name="Color Schemes"><string>Demo,010101,{columns},Linked</string></array>
        <array name="ANSI Color Palettes"><string>Linked,{columns}</string></array>"#
    );
    let session = format!(
        r#"<string name="Color Scheme">Demo</string><binary name="Normal Font v2">{}</binary>
        <dword name="Use Global ANSI Colors">1</dword><dword name="ANSI Color">1</dword>"#,
        hex(&font)
    );
    let plan = read(&global, &session);
    let p = &plan.rows[0].profile.as_ref().unwrap().prefs;
    assert_eq!(p.font_family.as_deref(), Some("Моно"));
    assert_eq!(p.font_size, Some(17));
    assert_eq!(
        p.face,
        Some(Face {
            weight: 700,
            italic: true,
            underline: true,
            strike: true
        })
    );
    assert_eq!(
        (p.foreground, p.background),
        (Some(0x004567), Some(0x084567))
    );
    assert_eq!(p.ansi_colors.unwrap()[15], 0x0F4567);
    assert!(plan.rows[0].report.review.is_empty());
    let mut settings = crate::settings::Settings::default();
    let mut next = plan.apply(&Catalog::default()).unwrap();
    plan.link_designs(&mut next.profiles, &mut settings);
    assert_eq!(
        next.profiles[0].prefs.terminal_profile.as_deref(),
        Some("Demo")
    );
    assert_eq!(next.profiles[0].prefs.font_size, Some(17));
    assert_eq!(
        next.profiles[0]
            .prefs
            .design(&settings)
            .style
            .colors
            .foreground,
        Some(0x004567)
    );

    let duplicate = read(&global.repeat(2), &session);
    let row = &duplicate.rows[0];
    assert!(row.report.review.contains("Color Scheme"));
    assert!(row.profile.as_ref().unwrap().prefs.foreground.is_none());
}

#[test]
fn selected_summary_counts_unknown_zero_and_omissions_only_for_checked_rows() {
    let mut plan = Plan::xml(r#"<VanDyke><key name="Sessions">
        <key name="One"><string name="Protocol Name">SSH2</string><string name="Hostname">one.test</string>
            <dword name="Unknown switching flag">0</dword><dword name="Scrollback">800</dword></key>
        <key name="Two"><string name="Protocol Name">SSH2</string><string name="Hostname">two.test</string>
            <dword name="Different flag">1</dword><dword name="Scrollback">900</dword></key>
        </key></VanDyke>"#, &Catalog::default()).unwrap();
    assert_eq!(plan.summary().fields.len(), 2);
    for row in &mut plan.rows {
        row.report.omitted.insert(Part::Scrollback);
    }
    plan.rows[1].checked = false;
    let summary = plan.summary();
    assert_eq!((summary.ready, summary.attention), (1, 0));
    assert_eq!(summary.fields, [("Unknown switching flag", 1)].into());
    assert_eq!(summary.omitted, [(Part::Scrollback.key(), 1)].into());
    plan.rows[0].checked = false;
    assert!(plan.summary().fields.is_empty());
    assert!(plan.summary().omitted.is_empty());
}

#[test]
fn keyboard_table_accepts_named_actions_without_sending_strings_or_losing_modifiers() {
    let plan = read(
        "",
        r#"<array name="Keymap v5">
        <string>N&#9;VK_F2&#9;VT_CURSOR_LEFT</string>
        <string>N VK_BACK "\010"</string>
        <string>N VK_DELETE "\177"</string>
        <string>N VK_NEXT VT_PF4</string>
        <string>C VK_TAB VT_PF1</string>
        <string>N VK_F4 "PRIVATE"</string>
        <string>N VK_F5 MENU_CMD</string></array>"#,
    );
    let profile = plan.rows[0].profile.as_ref().unwrap();
    let keys = &profile.prefs.keymap.as_ref().unwrap().bindings;
    assert_eq!(keys.len(), 4);
    assert_eq!(keys["f2"], "left");
    assert_eq!(keys["backspace"], "BS");
    assert_eq!(keys["delete"], "DEL");
    assert_eq!(keys["pagedown"], "f4");
    assert!(plan.summary().fields.contains_key("Keymap v5"));
}

#[test]
fn unsupported_bindings_and_invalid_transport_stay_in_review_without_values() {
    let plan = read(
        "",
        r#"<array name="Keymap v5"><string>VK_F2=VK_HOME</string><string>VK_F3=PRIVATE</string></array>
        <string name="Log Filename V2">PRIVATE</string><dword name="Start Log Upon Connect">1</dword>
        <dword name="TCP No Delay">5</dword><string name="IP Version">5</string>
        <dword name="ServerAliveCountMax">256</dword><string name="Compression List">zlib,none</string>"#,
    );
    let summary = plan.summary();
    for field in [
        "Keymap v5",
        "Log Filename V2",
        "TCP No Delay",
        "IP Version",
        "ServerAliveCountMax",
        "Compression List",
    ] {
        assert!(summary.fields.contains_key(field), "{field}");
    }
    let catalog = plan.apply(&Catalog::default()).unwrap();
    assert!(!serde_json::to_string(&catalog).unwrap().contains("PRIVATE"));
    let prefs = &catalog.profiles[0].prefs;
    assert_eq!(prefs.logging, Some(Logging::Text));
    let keys = prefs.keymap.as_ref().unwrap();
    assert_eq!(keys.bindings["f2"], "home");
    assert_eq!(keys.bindings.len(), 1);
    assert_eq!(
        (
            prefs.keepalive_max,
            prefs.nodelay,
            prefs.address_family,
            prefs.compression
        ),
        (None, None, None, None)
    );
}

#[test]
fn invalid_options_remain_visible_and_valid_local_colors_take_precedence() {
    let binary = hex(&[0x01, 0x23, 0x45, 0].repeat(16));
    let plan = read(
        "",
        &format!(
            r#"<binary name="Normal Font v2">00</binary>
        <binary name="ANSI Color RGB">{binary}</binary><dword name="Use Global ANSI Colors">0</dword>
        <dword name="Idle NO-OP Check">1</dword><dword name="Idle NO-OP Timeout">5000</dword>
        <dword name="Connect Timeout">601</dword>"#
        ),
    );
    let row = &plan.rows[0];
    let p = &row.profile.as_ref().unwrap().prefs;
    assert_eq!(p.ansi_colors, Some([0x012345; 16]));
    assert_eq!(
        (p.font_size, p.keepalive_secs, p.connect_timeout_secs),
        (None, None, None)
    );
    for field in ["Normal Font v2", "Idle NO-OP Timeout", "Connect Timeout"] {
        assert!(row.report.review.contains(field));
    }
}

#[test]
fn tables_import_disabled_fixed_and_dynamic_rules_without_commands() {
    let plan = read(
        "",
        r#"<array name="Port Forward Table V3">
        <string>1|PRIVATE|0.0.0.0,4000|1|one.example|4001||</string>
        <string>1|PRIVATE|4001|1|bad host|22||</string>
        <string>1|PRIVATE|4002|0|||</string>
        <string>1|PRIVATE|4003|1|host.test|0||</string>
        <string>1|PRIVATE|4004|1|host.test|1234|PRIVATE|</string></array>
        <array name="Port Forward Table V2"><string>PRIVATE|4000|1|one.example|4001||</string></array>
        <array name="Reverse Forward Table V2"><string>PRIVATE|4002|1|127.0.0.1|4003||</string></array>
        <dword name="Idle NO-OP Check">1</dword><dword name="Idle NO-OP Timeout">120</dword>
        <dword name="Connect Timeout">10</dword><string name="Idle String">PRIVATE</string>"#,
    );
    let row = &plan.rows[0];
    let p = &row.profile.as_ref().unwrap().prefs;
    assert_eq!(p.forwards.len(), 3);
    assert!(p.forwards.iter().all(|r| !r.enabled));
    let local = &p.forwards[0];
    assert!(!local.remote);
    assert_eq!(
        (local.listen_port, local.host.as_str(), local.port),
        (4000, "one.example", 4001)
    );
    assert!(p.forwards[1].dynamic);
    assert_eq!(p.forwards[1].listen_port, 4002);
    assert!(p.forwards[2].remote);
    assert_eq!(
        (p.keepalive_secs, p.connect_timeout_secs),
        (Some(120), Some(10))
    );
    assert!(row.report.review.contains("Port Forward Table V3"));
    assert!(!row.report.review.contains("Reverse Forward Table V2"));
    assert!(!serde_json::to_string(p).unwrap().contains("PRIVATE"));

    let disabled = read(
        "",
        r#"<dword name="Idle NO-OP Check">0</dword><dword name="Idle NO-OP Timeout">5</dword>"#,
    );
    assert_eq!(
        disabled.rows[0]
            .profile
            .as_ref()
            .unwrap()
            .prefs
            .keepalive_secs,
        Some(0)
    );
}
