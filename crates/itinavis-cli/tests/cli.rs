use serde_json::Value;
use std::{fs, path::Path, process::Command};
use tempfile::tempdir;

#[test]
fn master_password_keeps_piped_input_out_of_protected_workspaces() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("appearance");
    itinavis_config::write_config(&path, b"local settings").unwrap();
    let profile = itinavis_config::Protection::for_settings(&path).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
            .arg("--workspace")
            .arg(dir.path())
            .args(["stat", "."])
            .output()
            .unwrap()
    };
    assert!(run().status.success());
    profile
        .change_password("", Some("example password"))
        .unwrap();
    let encrypted = fs::read(&path).unwrap();
    let result = run();
    assert!(!result.status.success());
    assert_eq!(fs::read(&path).unwrap(), encrypted);
}

fn run(cwd: &Path, args: &[&str], expected: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
        .current_dir(cwd)
        .env_remove("ITINAVIS_SSH_TARGET")
        .args(args)
        .output()
        .unwrap();
    let message = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{args:?}: {message} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn command_paths_and_approvals_do_not_depend_on_shell_expansion() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("file a"), b"one").unwrap();
    fs::write(root.join("файл"), b"two").unwrap();
    run(root, &["mkdir", "dest"], 0);
    assert!(!root.join("dest").exists());
    run(root, &["mkdir", "dest", "--apply"], 0);
    let params = ["copy", "file a", "файл", "--to", "dest"];
    assert_eq!(run(root, &params, 0)["bytes"], 6);
    assert!(!root.join("dest/file a").exists());
    assert_eq!(
        run(root, &[&params[..], &["--apply"]].concat(), 0)["completed"],
        2
    );
    run(root, &params, 5);
    assert_eq!(run(root, &["list", "dest"], 0).as_array().unwrap().len(), 2);
    run(root, &["rename", "dest/file a", "a", "--apply"], 0);
    assert_eq!(run(root, &["stat", "dest/a"], 0)["bytes"], 3);
    run(root, &["rename", "dest/a", "../outside", "--apply"], 2);
    let preview = run(root, &["move", "dest/a", "--to", "."], 0);
    let token = preview["token"].as_str().unwrap();
    run(root, &["move", "dest/a", "--to", ".", "--apply"], 2);
    run(
        root,
        &["move", "dest/a", "--to", ".", "--approve", token],
        0,
    );
    assert_eq!(fs::read(root.join("a")).unwrap(), b"one");
    assert!(!root.join("dest/a").exists());
    let preview = run(root, &["delete", "dest"], 0);
    let token = preview["token"].as_str().unwrap();
    run(root, &["delete", "dest", "--approve", "bad"], 2);
    assert!(root.join("dest/файл").exists());
    run(root, &["delete", "dest", "--approve", token], 0);
    run(root, &["stat", "dest"], 4);
}

#[test]
fn mirror_requires_review_and_detects_saved_preview_drift() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("a")).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    fs::write(root.join("a/hello"), b"ok").unwrap();
    fs::write(root.join("b/old"), b"keep").unwrap();
    let opts = ["a", "b", "--checksum", "--mode", "mirror"];
    let job = run(
        root,
        &[&["compare"][..], &opts, &["--save", "sample.json"]].concat(),
        0,
    );
    let token = job["token"].as_str().unwrap();
    assert_eq!(run(root, &["run", "sample.json"], 0), job);
    run(root, &["run", "sample.json", "--apply"], 2);
    assert!(!root.join("b/hello").exists());
    fs::write(root.join("b/old"), b"edit").unwrap();
    run(root, &["run", "sample.json", "--approve", token], 2);
    assert_eq!(fs::read(root.join("b/old")).unwrap(), b"edit");
    let reviewed = run(root, &["run", "sample.json"], 0);
    let updated = reviewed["token"].as_str().unwrap();
    let result = run(
        root,
        &[&["sync"][..], &opts, &["--approve", updated]].concat(),
        0,
    );
    assert_eq!(result["completed"], 2);
    assert_eq!(
        run(root, &["run", "sample.json"], 0)["changes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn scheduled_job_runs_once_and_refuses_overlap() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("a")).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    fs::write(root.join("a/file"), b"data").unwrap();
    run(root, &["compare", "a", "b", "--save", "a/nested.json"], 2);
    run(
        root,
        &[
            "compare",
            "a",
            "b",
            "--save",
            "job.json",
            "--at",
            "2020-06-01T04:30[Europe/Moscow]",
        ],
        0,
    );
    run(root, &["compare", "a", "b", "--save", "job.json"], 5);
    let args = ["run", "job.json", "--due", "--apply"];
    let lock = fs::File::open(root.join("job.json")).unwrap();
    lock.try_lock().unwrap();
    run(root, &args, 8);
    drop(lock);
    assert_eq!(
        run(root, &["run", "job.json", "--due"], 0)["applied"],
        false
    );
    assert!(!root.join("job.json.state").exists());
    assert_eq!(run(root, &args, 0)["completed"], 1);
    assert!(root.join("job.json.state").is_file());
    assert_eq!(run(root, &args, 0)["status"], "not-due");
}

#[test]
fn no_credentials_in_diagnostics_and_no_cross_host_ssh_passwords() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for uri in [
        "sftp://u:secret@host/a",
        "sftp://u%3Asecret@host/a",
        "s3://secret@bucket",
        "s3://bucket/x?secret",
    ] {
        let msg = run(root, &["list", uri], 2);
        assert!(!msg.to_string().contains("secret"));
    }
    run(root, &["list", "sftp://u@host/dir"], 3);
    fs::write(
        root.join("invalid.json"),
        br#"{"version":1,"password":"secret"}"#,
    )
    .unwrap();
    let msg = run(root, &["run", "invalid.json"], 2);
    assert!(!msg.to_string().contains("secret"));
}

#[test]
fn watch_observes_new_files_and_cancel_interrupts_the_job() {
    use std::{
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("a")).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    fs::write(root.join("a/initial"), b"1").unwrap();
    run(
        root,
        &["compare", "a", "b", "--save", "watch.json", "--checksum"],
        0,
    );
    let args = [
        "run",
        "watch.json",
        "--watch",
        "--apply",
        "--cancel-file",
        "stop",
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
        .current_dir(root)
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut wait_for = |path: &str| {
        while !root.join(path).exists() {
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("watch did not deliver {path}");
            }
            assert!(child.try_wait().unwrap().is_none());
            thread::sleep(Duration::from_millis(25));
        }
    };
    wait_for("b/initial");
    fs::write(root.join("a/second"), b"2").unwrap();
    wait_for("b/second");
    fs::write(root.join("stop"), b"").unwrap();
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(child.wait().unwrap().code(), Some(6));
    run(root, &args, 6);
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 with the disposable loopback fixture"]
fn sftp_analysis_keeps_all_nested_folders_and_matches_quick_totals() {
    use std::{env, path::PathBuf};

    let workspace = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(workspace.join("known_hosts").is_file());
    assert_eq!(env::var("ITINAVIS_TEST_SSH_HOST").unwrap(), "127.0.0.1");
    assert_eq!(env::var("ITINAVIS_TEST_SSH_USER").unwrap(), "itinavis");
    let port: u16 = env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap();
    let target = format!("itinavis@127.0.0.1:{port}");
    let uri = format!("sftp://{target}");
    let run = |args: &[&str]| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_itinavis-cli"))
            .env_remove("ITINAVIS_SSH_KEY")
            .env_remove("ITINAVIS_SSH_AGENT")
            .env("ITINAVIS_SSH_TARGET", &target)
            .env(
                "ITINAVIS_SSH_PASSWORD",
                env::var_os("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
            )
            .arg("--workspace")
            .arg(&workspace)
            .args(args)
            .output()
            .unwrap();
        let result = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{args:?}: {result}");
        result
    };
    // Work entirely inside the disposable container. One link points back to
    // the root so following it would duplicate the tree.
    let setup = "set -e; mkdir /tmp/itinavis-analysis; cd /tmp/itinavis-analysis; \
                 mkdir empty; printf x > top; ln -s . loop; \
                 for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16; do \
                 mkdir -p d$i/sub; printf abc > d$i/a; printf 1234 > d$i/sub/b; done";
    run(&["exec", &uri, setup, "--apply"]);
    let root = format!("{uri}/tmp/itinavis-analysis");
    for depth in ["0", "1"] {
        let result = run(&["analyze", &root, "--depth", depth]);
        let report = &result["roots"][0];
        assert_eq!(report["complete"], true);
        assert_eq!(report["files"], 33);
        assert_eq!(report["folders"], 34);
        assert_eq!(report["bytes"], 113);
        if depth == "1" {
            let rows = report["rows"].as_array().unwrap();
            assert_eq!(rows.len(), 18);
            for i in 1..=16 {
                let name = format!("d{i}");
                let row = rows.iter().find(|r| r["path"] == name).unwrap();
                assert_eq!(row["bytes"], 7);
                assert_eq!(row["complete"], true);
            }
        }
    }
}

#[test]
fn nested_roots_share_one_report_and_export_without_overwrite() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("a/sub")).unwrap();
    fs::write(root.join("a/sub/Тест.txt"), b"three").unwrap();
    fs::write(root.join("a/=formula"), b"x").unwrap();
    let analyzed = run(
        root,
        &["analyze", "a/sub", "a", "--export", "report.json"],
        0,
    );
    assert_eq!(analyzed["roots"][0]["reused"], true);
    assert_eq!(analyzed["roots"][0]["bytes"], 5);
    assert_eq!(analyzed["roots"][1]["bytes"], 6);
    assert_eq!(analyzed["roots"][1]["files"], 2);
    let exported: Value =
        serde_json::from_slice(&fs::read(root.join("report.json")).unwrap()).unwrap();
    assert_eq!(exported["roots"][1]["rows"].as_array().unwrap().len(), 3);
    run(root, &["analyze", "a", "--export", "report.json"], 5);
    let matches = run(
        root,
        &[
            "search",
            "a",
            "--name",
            "тес",
            "--extension",
            ".txt",
            "--path",
            "sub/",
            "--kind",
            "file",
            "--since",
            "2000-01-01T00:00:00Z",
            "--min-bytes",
            "5",
            "--max-bytes",
            "5",
        ],
        0,
    );
    assert_eq!(matches["roots"][0]["matches"], 1);
    assert_eq!(matches["roots"][0]["rows"][0]["bytes"], 5);
    let limit = run(root, &["analyze", "a", "--depth", "1", "--limit", "1"], 0);
    assert_eq!(limit["roots"][0]["matches"], 2);
    assert_eq!(limit["roots"][0]["shown"], 1);
    let partial = run(root, &["search", "missing", "a", "--export", "out.csv"], 7);
    assert_eq!(partial["complete"], false);
    assert_eq!(partial["roots"][1]["files"], 2);
    let csv = fs::read_to_string(root.join("out.csv")).unwrap();
    assert!(csv.contains("'=formula"));
    run(root, &["analyze", "a", "--cancel-file", "out.csv"], 6);
    run(root, &["search", "a", "--since", "yesterday"], 2);
}
