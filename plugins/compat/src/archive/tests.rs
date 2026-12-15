use super::invoke;
use crate::filesystem;
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

#[test]
fn wcx_and_wfx_support_unicode_ansi_and_pre_extended_headers() {
    for mode in ["wide", "ansi", "legacy"] {
        let temp = tempfile::tempdir().unwrap();
        let plugin = temp.path().join("vfs.dll");
        let archive = temp.path().join("data.arc");
        std::fs::write(&archive, b"archive").unwrap();
        let mut rustc = Command::new("rustc");
        rustc
            .current_dir(temp.path())
            .args(["--edition=2024", "--crate-type=cdylib"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/legacy_vfs.rs"))
            .arg("-o")
            .arg(&plugin);
        if mode != "wide" {
            rustc.args(["--cfg", "ansi"]);
        }
        if mode == "legacy" {
            rustc.args(["--cfg", "legacy"]);
        }
        assert!(rustc.status().unwrap().success());

        let file = if mode == "wide" {
            "заметка.txt"
        } else {
            "note.txt"
        };
        let request = |wc: bool, op: &str, path: &str| {
            if wc {
                invoke(&plugin, &json!({"op":op,"path":path,"archive":archive}))
            } else {
                filesystem::invoke(&plugin, &json!({"op":op,"path":path}))
            }
        };
        let list = |wc, path: &str| {
            serde_json::from_slice::<Value>(&request(wc, "list", path).unwrap()).unwrap()
        };
        let large = if mode == "legacy" {
            100_000_000u64
        } else {
            4_394_967_296u64
        };
        assert_eq!(
            list(true, "/"),
            json!([
                {"name":"dir","kind":"folder"},
                {"name":"empty","kind":"folder"},
                {"name":"too-big.bin","kind":"file","size":large}
            ])
        );
        assert_eq!(
            list(false, "/"),
            json!([
                {"name":"dir","kind":"folder"},
                {"name":"huge","kind":"file","size":4294967296u64}
            ])
        );
        assert_eq!(
            list(true, "/dir"),
            json!([
                {"name":"nested","kind":"folder"},
                {"name":file,"kind":"file","size":3}
            ])
        );
        assert_eq!(
            list(false, "/dir"),
            json!([{"name":file,"kind":"file","size":3}])
        );
        for wc in [true, false] {
            assert_eq!(list(wc, "/empty"), json!([]));
            assert_eq!(
                request(wc, "read", &format!("/dir/{file}")).unwrap(),
                b"a\0b"
            );
            assert!(request(wc, "read", "/../escape").is_err());
            assert!(request(wc, "list", "/missing").is_err());
            assert!(request(wc, "read", "/missing").is_err());
            assert!(request(wc, "write", "/dir").is_err());
            let large = if wc { "/too-big.bin" } else { "/huge" };
            assert_eq!(
                request(wc, "read", large).unwrap_err().kind(),
                ErrorKind::FileTooLarge
            );
        }
        assert_eq!(std::fs::read(&archive).unwrap(), b"archive");
    }
}
