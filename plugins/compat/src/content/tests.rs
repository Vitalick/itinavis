use super::*;
use serde_json::json;
use std::{fs, process::Command};

#[test]
fn metadata_supports_unicode_and_legacy_modules() {
    let temp = tempfile::tempdir().unwrap();
    for ansi in [false, true] {
        let plugin = temp
            .path()
            .join(if ansi { "legacy.wdx" } else { "demo.wdx64" });
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/content.rs");
        let mut rustc = Command::new("rustc");
        rustc
            .args(["--edition=2024", "--crate-type=cdylib"])
            .arg(fixture);
        if ansi {
            rustc.args(["--cfg", "ansi"]);
        }
        assert!(
            rustc
                .arg("-o")
                .arg(&plugin)
                .current_dir(temp.path())
                .status()
                .unwrap()
                .success()
        );
        let file = temp.path().join(if ansi { "local.txt" } else { "猫.txt" });
        fs::write(&file, b"").unwrap();
        let title = if ansi { "legacy" } else { "Текст 猫" };
        let report = invoke(&plugin, &json!({"op":"content","path":file})).unwrap();
        assert_eq!(
            String::from_utf8(report).unwrap(),
            format!("Title: {title}\nCount · bytes: 6000000000\nType: text\n")
        );
        let request =
            |r: Value| serde_json::from_slice::<Value>(&invoke(&plugin, &r).unwrap()).unwrap();
        assert_eq!(
            request(json!({"op":"content","mode":"fields"})),
            json!(["Title", "Count.bytes", "Count.blocks", "Type", "Empty"])
        );
        assert_eq!(
            request(
                json!({"op":"content","mode":"values","paths":[file,"relative"],
                "fields":["Count.blocks","Unknown","Title","Empty"]})
            ),
            json!([["7", null, title, null], [null, null, null, null]])
        );
        assert!(invoke(&plugin, &json!({"op":"content","path":temp.path()})).is_err());
        assert!(
            invoke(
                &plugin,
                &json!({"op":"content","mode":"values","paths":[file],
            "fields":vec!["Title";MAX_COLUMNS+1]})
            )
            .is_err()
        );
    }
}

#[test]
fn runtime_type_controls_binary_decoding() {
    let check = |kind, data: &[u8], expected| {
        let mut buf = [0; MAX_VALUE];
        buf[..data.len()].copy_from_slice(data);
        assert_eq!(decode(kind, &buf, true).unwrap().as_deref(), Some(expected));
    };
    check(1, &(-42i32).to_le_bytes(), "-42");
    check(3, &3.5f64.to_le_bytes(), "3.5");
    check(3, &[0, 0, 0, 0, 0, 0, 0, 0, 65, 0], "A");
    check(4, &[234, 7, 5, 0, 6, 0], "2026-05-06");
    check(5, &[4, 0, 5, 0, 6, 0], "04:05:06");
    check(6, &[1], "true");
    check(
        10,
        &116444736000000000u64.to_le_bytes(),
        "1970-01-01 00:00:00 UTC",
    );
    for kind in [-4, -3, -2, -1, 0, 9, 12, 100] {
        assert_eq!(decode(kind, &[0; MAX_VALUE], true).unwrap(), None);
    }
}
