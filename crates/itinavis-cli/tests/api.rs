use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
};

fn session(cwd: &Path, options: &[&str], input: &str, code: i32) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
        .current_dir(cwd)
        .arg("api")
        .args(options)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{text} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
fn find<'a>(all: &'a [Value], id: &str) -> &'a Value {
    all.iter().find(|row| row["id"] == id).unwrap()
}

#[test]
fn json_stream_responds_without_eof_and_uses_cli_results() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("файл с пробелами"), b"data").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
        .current_dir(dir.path())
        .arg("api")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    for req in [
        json!({"id":"online","method":"capabilities"}),
        json!({"id":1,"method":"stat","args":["файл с пробелами"]}),
        json!({"id":2,"method":"search","args":[".","--name","пробел"]}),
    ] {
        writeln!(stdin, "{req}").unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let result: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(result["id"], req["id"]);
        assert_eq!(result["code"], 0, "{result}");
        match req["method"].as_str().unwrap() {
            "capabilities" => assert_eq!(result["result"]["permissions"]["write"], false),
            "stat" => assert_eq!(result["result"]["bytes"], 4),
            "search" => assert_eq!(result["result"]["roots"][0]["matches"], 1),
            _ => unreachable!(),
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn api_denies_unlisted_commands_writes_and_profile_switches() {
    let dir = tempfile::tempdir().unwrap();
    let rows = session(
        dir.path(),
        &[],
        r#"{"id":"mkdir","method":"mkdir","args":["new","--apply"]}
{"id":"exec","method":"exec","args":["sftp://host","whoami"]}
{"id":"workspace","method":"stat","args":[".","--workspace=settings"]}
{"id":"recursive","method":"api"}
{"id":"profile","method":"run","args":["example.json"]}
{"id":"export","method":"analyze","args":[".","--export=file.json"]}
{"id":"remote","method":"list","args":["sftp://user:secret@host"]}
{"id":"extra","method":"list","args":["."],"unexpected":"secret"}
{"id":"mkdir","method":"list","args":["."]}
not-json
{"id":"ok","method":"list","args":["."]}
"#,
        0,
    );
    assert_eq!(rows.len(), 11);
    for id in ["mkdir", "workspace", "export", "remote"] {
        assert_eq!(find(&rows, id)["code"], 3, "{rows:?}");
    }
    for id in ["exec", "recursive", "profile"] {
        assert_eq!(find(&rows, id)["code"], 2);
    }
    assert_eq!(find(&rows, "ok")["result"], json!([]));
    assert!(!format!("{rows:?}").contains("secret"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn scripts_validate_before_writing_and_stop_at_first_runtime_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("script.jsonl");
    let script = r#"{"id":"a","method":"mkdir","args":["out","--apply"]}
{"id":"b","method":"exec","args":["ignored"]}"#;
    fs::write(&path, script).unwrap();
    let opts = ["--file", "script.jsonl", "--allow-write"];
    let result = session(dir.path(), &opts, "", 2);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["id"], "b");
    assert!(!dir.path().join("out").exists());
    fs::write(
        &path,
        r#"{"id":"a","method":"mkdir","args":["out","--apply"]}
{"id":"b","method":"stat","args":["absent"]}
{"id":"c","method":"mkdir","args":["later","--apply"]}"#,
    )
    .unwrap();
    let result = session(dir.path(), &opts, "", 4);
    assert!(dir.path().join("out").is_dir());
    assert!(!dir.path().join("later").exists());
    assert_eq!(result.len(), 2);
    assert_eq!(result[1]["code"], 4);
    fs::write(&path, "x".repeat(65537)).unwrap();
    assert_eq!(session(dir.path(), &opts, "", 2)[0]["code"], 2);
    fs::write(&path, r#"{"id":"a","method":"stat","args":["out"]}"#).unwrap();
    fs::write(dir.path().join("stop"), b"").unwrap();
    session(
        dir.path(),
        &["--file", "script.jsonl", "--cancel-file", "stop"],
        "",
        6,
    );
}

#[test]
fn cancelling_an_active_scan_and_queued_write_does_not_execute_the_write() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("left")).unwrap();
    fs::create_dir(dir.path().join("right")).unwrap();
    fs::File::create(dir.path().join("left/large"))
        .unwrap()
        .set_len(64 * 1024 * 1024)
        .unwrap();
    let result = session(
        dir.path(),
        &["--allow-write"],
        r#"{"id":"scan","method":"compare","args":["left","right","--checksum"]}
{"id":"later","method":"mkdir","args":["never","--apply"]}
{"id":"status","method":"status","target":"later"}
{"id":"cancel-write","method":"cancel","target":"later"}
{"id":"cancel-read","method":"cancel","target":"scan"}
"#,
        0,
    );
    assert_eq!(find(&result, "status")["result"]["running"], false);
    assert_eq!(
        find(&result, "cancel-write")["result"]["cancel_requested"],
        true
    );
    assert_eq!(find(&result, "later")["code"], 6);
    assert_eq!(find(&result, "scan")["code"], 6);
    assert!(!dir.path().join("never").exists());
}

#[test]
fn reviewed_deletion_requires_both_launch_flags_and_a_fresh_token() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("item");
    fs::write(&file, b"keep").unwrap();
    let preview = session(
        dir.path(),
        &[],
        r#"{"id":"p","method":"delete","args":["item"]}"#,
        0,
    );
    let approve =
        json!({"id":1,"method":"delete","args":["item","--approve",preview[0]["result"]["token"]]})
            .to_string();
    assert_eq!(
        session(dir.path(), &["--allow-write"], &approve, 0)[0]["code"],
        3
    );
    fs::write(&file, b"changed").unwrap();
    let opts = ["--allow-write", "--allow-reviewed"];
    assert_eq!(session(dir.path(), &opts, &approve, 0)[0]["code"], 2);
    assert!(file.exists());
    let preview = session(
        dir.path(),
        &[],
        r#"{"id":"p","method":"delete","args":["item"]}"#,
        0,
    );
    let approve =
        json!({"id":1,"method":"delete","args":["item","--approve",preview[0]["result"]["token"]]})
            .to_string();
    assert_eq!(session(dir.path(), &opts, &approve, 0)[0]["code"], 0);
    assert!(!file.exists());
}

#[test]
fn malformed_limits_are_rejected_before_script_execution() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("batch.jsonl");
    let write = json!({"id":"write","method":"mkdir","args":["new","--apply"]});
    for bad in [
        json!({"id":"args","method":"copy","args":vec!["item";65]}),
        json!({"id":"limit","method":"search","args":["a","b","--limit=2501"]}),
        json!({"id":"write","method":"list","args":["."]}),
        json!({"id":"call","method":"cancel","target":"write"}),
    ] {
        fs::write(&script, format!("{write}\n{bad}\n")).unwrap();
        session(
            dir.path(),
            &["--file", "batch.jsonl", "--allow-write"],
            "",
            2,
        );
        assert!(!dir.path().join("new").exists());
    }
}
