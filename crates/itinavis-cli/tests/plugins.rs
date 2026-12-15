//! Each CLI process loads a fresh registry, without changing the environment
//! of the test runner or any other tests running at the same time.
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(root: &Path, disabled: &str, args: &[&str], success: bool) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
        .current_dir(root)
        .env("ITINAVIS_DISABLE_PLUGINS", disabled)
        .env_remove("ITINAVIS_SSH_TARGET")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        result.status.success(),
        success,
        "{args:?} {:?} {} {}",
        result.status,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
    if !success {
        assert!(
            reply["error"].as_str().unwrap().contains("plugin"),
            "{reply}"
        );
    }
    reply
}

#[test]
fn totals_and_search_do_not_start_the_map_provider() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("a")).unwrap();
    fs::write(root.join("a/sample"), b"abc").unwrap();
    for args in [
        &["analyze", "a", "a", "--depth", "0"][..],
        &["search", "a", "--name", "sample"][..],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
            .current_dir(root)
            .env("ITINAVIS_SIZE_ANALYZER", root.join("missing.exe"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(reply["roots"][0]["bytes"], 3);
        if args[0] == "analyze" {
            assert_eq!(reply["roots"][0]["rows"], json!([]));
            assert_eq!(reply["roots"][1]["reused"], true);
        } else {
            assert_eq!(reply["roots"][0]["matches"], 1);
        }
    }
}

#[test]
fn disabled_commands_cannot_write_or_open_connections() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    run(root, "files", &["mkdir", "new", "--apply"], false);
    assert!(!root.join("new").exists());
    run(
        root,
        "analysis",
        &["analyze", ".", "--export", "tree.json"],
        false,
    );
    assert!(!root.join("tree.json").exists());
    run(root, "analysis", &["analyze", ".", "--depth", "0"], true);
    run(
        root,
        "analysis,sftp",
        &["analyze", "sftp://user@localhost", "--depth", "0"],
        false,
    );
    run(root, "search", &["search", "."], false);
    run(root, "transfers", &["copy", "missing", "--to", "."], false);
    let target = "sftp://user@localhost";
    run(root, "ssh", &["list", target], false);
    run(root, "sftp", &["sftp", target], false);
    run(root, "ssh", &["key", "missing.pub"], false);
    run(root, "ssh", &["exec", target, "pwd"], false);
    // A non-PTY SSH command needs neither the SFTP subsystem nor a terminal.
    let preview = run(root, "sftp,terminal", &["exec", target, "pwd"], true);
    assert_eq!(preview["applied"], false);
}

#[test]
fn api_reports_available_methods_and_validates_every_endpoint_before_writes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let script = root.join("commands.jsonl");
    let api = [
        "api",
        "--file",
        "commands.jsonl",
        "--allow-write",
        "--allow-remote",
    ];
    fs::write(&script, r#"{"id":1,"method":"capabilities"}"#).unwrap();
    let capabilities = run(root, "search,transfers", &api, true);
    let methods = capabilities["result"]["methods"].as_array().unwrap();
    assert!(methods.contains(&json!("list")));
    assert!(methods.contains(&json!("plugins")));
    for method in ["search", "copy", "move", "compare", "sync"] {
        assert!(!methods.contains(&json!(method)));
    }
    fs::write(&script, r#"{"id":2,"method":"plugins"}"#).unwrap();
    let plugins = run(root, "files", &api, true);
    let entries = plugins["result"]["plugins"].as_array().unwrap();
    let entry = |id: &str| entries.iter().find(|e| e["id"] == id).unwrap();
    assert_eq!(entry("files")["status"], "disabled");
    assert_eq!(entry("sftp")["status"], "dependency");
    assert_eq!(entry("sftp")["enabled"], false);

    fs::write(
        &script,
        r#"{"id":3,"method":"mkdir","args":["new","--apply"]}
{"id":4,"method":"copy","args":["missing","ftps://localhost/file","--to","."]}"#,
    )
    .unwrap();
    let reply = run(root, "ftp", &api, false);
    assert_eq!(reply["id"], 4);
    assert!(!root.join("new").exists());
}

#[test]
fn saved_jobs_recheck_their_providers_before_running() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("a")).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    run(root, "", &["compare", "a", "b", "--save", "job.json"], true);
    run(root, "transfers", &["run", "job.json"], false);
    let path = root.join("job.json");
    let mut job: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    job["right"] = json!("sftp://user@localhost");
    fs::write(path, serde_json::to_vec(&job).unwrap()).unwrap();
    run(root, "ssh", &["run", "job.json", "--apply"], false);
}
