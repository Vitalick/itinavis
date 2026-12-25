use super::*;
use format::INVALID_GROUP;

const SAMPLE: &str = r#"<VanDyke>
<key name="Credentials"><key name="Cred">
  <string name="Username">user</string><binary name="Password">SECRET_CREDENTIAL</binary>
</key></key>
<key name="Sessions"><key name="Тест"><key name="Example">
  <string name="Protocol Name">SSH2</string><string name="Transfer Protocol Name">SFTP</string>
  <string name="Hostname">demo.test</string><string name="Credential Title">Cred</string>
  <string name="Identity Filename V2">SECRET_PATH</string>
  <string name="Logon Script">SECRET_SCRIPT</string><binary name="Password V2">SECRET_SESSION</binary>
  <dword name="Scrollback">40</dword>
</key></key></key>
<key name="Commands"><string name="Run">SECRET_COMMAND</string></key></VanDyke>"#;

/// # Safety
/// Tests pass one mutable vector and the plugin passes a live response.
unsafe extern "C" fn copy_result(ctx: *mut c_void, data: *const u8, len: usize) -> u32 {
    // SAFETY: ctx is a pointer to the exclusive vector provided by invoke.
    let output = unsafe { &mut *ctx.cast::<Vec<u8>>() };
    if !output.is_empty() || data.is_null() || len == 0 || len > RESULT_LIMIT {
        return INVALID_XML;
    }
    // SAFETY: the plugin holds the response alive until this callback returns.
    output.extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
    SUCCESS
}

fn invoke(bytes: &[u8]) -> (u32, Vec<u8>) {
    invoke_with(bytes, itinavis_import_xml_v1)
}

fn invoke_with(bytes: &[u8], parse: format::ReadXml) -> (u32, Vec<u8>) {
    let mut output = Vec::new();
    let ctx = std::ptr::from_mut(&mut output).cast::<c_void>();
    // SAFETY: the input and exclusive output slot outlive the synchronous parse.
    let status = unsafe { parse(bytes.as_ptr(), bytes.len(), ctx, copy_result) };
    (status, output)
}

#[test]
fn command_manager_exports_only_deduplicated_saved_send_text_to_v2() {
    let sample = r#"<VanDyke>
      <key name="Commands"><key name="__Commands__"><array name="Default">
        <string>SEND,first\\nsecond\\r\\n,Multiline,,,0,1,,</string>
        <string>SEND,first\\nsecond\\r\\n,Multiline,,,0,1,,</string>
        <string>SEND,echo a\,b ,Comma,,,0,1,,</string>
        <string>SEND,"echo ""x,y"" &amp; z",Quoted,,,0,1,,</string>
        <string>SCRIPT,SECRET_SCRIPT,Script,,,0,1,,</string>
        <string>SEND,SECRET_INVALID,../name,,,0,1,,</string>
        <string>SEND,SECRET_TRUNCATED</string>
      </array></key>
      <key name="Team"><key name="__Commands__"><array name="Tools">
        <string>SEND,пример ,Команда,,,0,1,,</string>
      </array></key></key></key>
      <key name="ButtonBarV5"><array name="Default"><string>SEND,SECRET_BUTTON,Button,,,0,1,,</string></array></key>
      <key name="Credentials"><string name="Command">SECRET_CREDENTIAL</string></key>
    </VanDyke>"#;
    assert_eq!(invoke(sample.as_bytes()), (INVALID_XML, vec![]));
    let (status, bytes) = invoke_with(sample.as_bytes(), itinavis_import_xml_v2);
    assert_eq!(status, SUCCESS);
    assert!(!std::str::from_utf8(&bytes).unwrap().contains("SECRET_"));
    let export: wire::Export<itinavis_terminal::Emulation, itinavis_ssh_api::PortForward> =
        serde_json::from_slice(&bytes).unwrap();
    assert!(export.rows.is_empty());
    assert_eq!(export.excluded, ["ButtonBarV5"]);
    let commands = export.commands.unwrap();
    assert_eq!(commands.skipped, 3);
    assert_eq!(
        commands.entries,
        [
            ("Default/Comma".into(), "echo a,b ".into()),
            ("Default/Multiline".into(), "first\nsecond\n".into()),
            ("Default/Quoted".into(), "echo \"x,y\" & z".into()),
            ("Team/Tools/Команда".into(), "пример ".into()),
        ]
    );
}

#[test]
fn export_returns_selected_options_and_never_secret_values() {
    let (status, bytes) = invoke(SAMPLE.as_bytes());
    assert_eq!(status, SUCCESS);
    let response: wire::Export<itinavis_terminal::Emulation, itinavis_ssh_api::PortForward> =
        serde_json::from_slice(&bytes).unwrap();
    assert!(!std::str::from_utf8(&bytes).unwrap().contains("SECRET_"));
    assert_eq!(response.excluded, ["Commands"]);
    assert_eq!(response.rows.len(), 1);
    let row = &response.rows[0];
    assert_eq!(row.group, "Тест");
    assert_eq!(row.username, "user");
    assert_eq!(row.class, format::SSH);
    assert_eq!(row.prefs.scrollback, Some(40));
    assert!(row.report.also_sftp && row.report.external_key && row.report.inherited);
    assert!(row.report.review.contains("Logon Script"));
    for encode in [u16::to_be_bytes, u16::to_le_bytes] {
        let utf16 = std::iter::once(0xfeff)
            .chain(SAMPLE.encode_utf16())
            .flat_map(encode)
            .collect::<Vec<_>>();
        assert_eq!(invoke(&utf16).1, bytes);
    }
}

#[test]
fn nested_sessions_restore_the_parent_group_for_siblings() {
    let input = br#"<VanDyke><key name="Sessions">
      <key name="parent"><key name="nested"><key name="one"><dword name="Is Session">1</dword></key></key>
      <key name="two"><dword name="Is Session">1</dword></key></key>
      <key name="three"><dword name="Is Session">1</dword></key>
    </key></VanDyke>"#;
    let (status, bytes) = invoke(input);
    assert_eq!(status, SUCCESS);
    let response: wire::Export<itinavis_terminal::Emulation, itinavis_ssh_api::PortForward> =
        serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        response
            .rows
            .iter()
            .map(|r| r.group.as_str())
            .collect::<Vec<_>>(),
        ["parent/nested", "parent", ""]
    );
}

#[test]
#[ignore = "Set ITINAVIS_TEST_IMPORT_XML to a local unencrypted export. Prints counts only."]
fn local_saved_command_export() {
    let path = std::env::var_os("ITINAVIS_TEST_IMPORT_XML").unwrap();
    let input = Zeroizing::new(std::fs::read(path).unwrap());
    let (status, bytes) = invoke_with(&input, itinavis_import_xml_v2);
    let bytes = Zeroizing::new(bytes);
    assert_eq!(status, SUCCESS);
    let export: wire::Export<itinavis_terminal::Emulation, itinavis_ssh_api::PortForward> =
        serde_json::from_slice(&bytes).unwrap();
    let commands = export.commands.unwrap();
    assert!(!commands.entries.is_empty());
    eprintln!(
        "Sessions {}, saved commands {}, skipped commands {}, multiline commands {}",
        export.rows.len(),
        commands.entries.len(),
        commands.skipped,
        commands
            .entries
            .iter()
            .filter(|(_, body)| body.contains('\n'))
            .count()
    );
}

#[test]
fn invalid_inputs_return_no_partial_response() {
    for input in [
        &[][..],
        &[0xff, 0xfe, 0x11],
        &[0xfe, 0xff, 0xd8, 0x00],
        &[0xff],
        b"<VanDyke/>",
        b"<VanDyke><key name=\"Sessions\"/></VanDyke>",
        format!("<!DOCTYPE VanDyke>{SAMPLE}").as_bytes(),
    ] {
        assert_eq!(invoke(input), (INVALID_XML, vec![]));
    }
    let invalid = SAMPLE.replace("Тест", "../other");
    assert_eq!(invoke(invalid.as_bytes()), (INVALID_GROUP, vec![]));
    let many = format!(
        r#"<VanDyke><key name="Sessions">{}</key></VanDyke>"#,
        r#"<key name="Test"><dword name="Is Session">1</dword></key>"#
            .repeat(format::MAX_SESSIONS + 1)
    );
    assert_eq!(invoke(many.as_bytes()), (INVALID_XML, vec![]));
}
