use super::{Catalog, Plan};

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
fn normal_font_and_named_palette_are_resolved_without_changing_shared_defaults() {
    let mut font = [0; 96];
    font[..4].copy_from_slice(&(-17_i32).to_le_bytes());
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
        (p.foreground, p.background),
        (Some(0x004567), Some(0x084567))
    );
    assert_eq!(p.ansi_colors.unwrap()[15], 0x0F4567);
    assert!(plan.rows[0].report.review.is_empty());

    let duplicate = read(&global.repeat(2), &session);
    let row = &duplicate.rows[0];
    assert!(row.report.review.contains("Color Scheme"));
    assert!(row.profile.as_ref().unwrap().prefs.foreground.is_none());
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
fn tables_import_only_disabled_fixed_targets_and_do_not_consume_commands() {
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
    assert_eq!(p.forwards.len(), 2);
    assert!(p.forwards.iter().all(|r| !r.enabled));
    let local = &p.forwards[0];
    assert!(!local.remote);
    assert_eq!(
        (local.listen_port, local.host.as_str(), local.port),
        (4000, "one.example", 4001)
    );
    assert!(p.forwards[1].remote);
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
