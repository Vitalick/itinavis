use super::*;
use itinavis_files::LocalFiles;
use std::{fs, sync::Arc};

fn fixture(apply: bool) -> (tempfile::TempDir, Session) {
    let temp = tempfile::tempdir().unwrap();
    let dir = |name: &str| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        Location {
            source: Arc::new(LocalFiles),
            path,
        }
    };
    let session = Session {
        uri: "sftp://user@host".into(),
        remote: dir("remote"),
        local: dir("local"),
        apply,
    };
    (temp, session)
}
fn call(session: &mut Session, input: &str) -> io::Result<Value> {
    session.execute(&parse(input)?)
}

#[test]
fn shell_quotes_preserve_windows_paths_and_never_expand_syntax() {
    assert_eq!(
        parse(r#"put 'C:\my files\test.txt' "a b""#).unwrap(),
        ["put", r"C:\my files\test.txt", "a b"]
    );
    assert_eq!(
        parse(r"put C:\files\A\file.txt").unwrap(),
        ["put", r"C:\files\A\file.txt"]
    );
    assert_eq!(
        parse(r#"get имя\ файла '#folder'"#).unwrap(),
        ["get", "имя файла", "#folder"]
    );
    assert_eq!(parse("stat #version").unwrap(), ["stat", "#version"]);
    assert_eq!(parse("ls '$HOME'").unwrap(), ["ls", "$HOME"]);
    assert!(parse("stat \"broken").is_err());
    assert!(parse(&"a".repeat(LIMIT + 1)).is_err());
}

#[test]
fn independent_working_directories_and_path_guards() -> io::Result<()> {
    let (_temp, mut shell) = fixture(true);
    let initial = shell.remote.path.clone();
    let local_initial = shell.local.path.clone();
    call(&mut shell, "mkdir 'новая папка'")?;
    call(&mut shell, "cd 'новая папка'")?;
    call(&mut shell, "lmkdir work")?;
    call(&mut shell, "lcd work")?;
    assert_eq!(shell.remote.path, initial.join("новая папка"));
    assert_eq!(shell.local.path, local_initial.join("work"));
    assert!(call(&mut shell, "cd missing").is_err());
    assert!(call(&mut shell, "rm ..").is_err());
    assert!(call(&mut shell, "rename . changed").is_err());
    assert!(call(&mut shell, "get sftp://user@other/data").is_err());
    assert!(call(&mut shell, "put s3://another/key").is_err());
    assert_eq!(
        remote(&shell.remote, "/folder/../../x")?.path,
        Path::new("/x")
    );
    call(&mut shell, "lcd ..")?;
    call(&mut shell, "cd ..")?;
    assert_eq!(shell.remote.path, initial);
    assert_eq!(shell.local.path, local_initial);
    assert_eq!(call(&mut shell, "ls")?.as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
fn transfers_are_previews_until_enabled_and_never_overwrite() -> io::Result<()> {
    let (_temp, mut shell) = fixture(false);
    fs::write(shell.remote.path.join("read me"), b"download")?;
    fs::write(shell.local.path.join("file"), b"upload")?;
    assert_eq!(call(&mut shell, "get 'read me'")?["applied"], false);
    assert_eq!(call(&mut shell, "mkdir target")?["applied"], false);
    assert!(!shell.remote.path.join("target").exists());
    assert!(!shell.local.path.join("read me").exists());
    shell.apply = true;
    call(&mut shell, "get 'read me'")?;
    assert_eq!(fs::read(shell.local.path.join("read me"))?, b"download");
    assert_eq!(
        call(&mut shell, "get 'read me'").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    call(&mut shell, "mkdir target")?;
    call(&mut shell, "put file target")?;
    call(&mut shell, "rename target/file --apply")?;
    assert_eq!(
        fs::read(shell.remote.path.join("target/--apply"))?,
        b"upload"
    );
    assert_eq!(call(&mut shell, "stat target/--apply")?["bytes"], 6);
    assert!(call(&mut shell, "rename target/--apply ../escape").is_err());
    Ok(())
}

#[test]
fn deletion_requires_explicit_review_even_in_a_writable_shell() -> io::Result<()> {
    let (_temp, mut shell) = fixture(false);
    let file = shell.remote.path.join("remove me");
    fs::write(&file, b"keep")?;
    let request = |preview: Value| {
        format!(
            "rm 'remove me' --approve {}",
            preview["token"].as_str().unwrap()
        )
    };
    let old = request(call(&mut shell, "rm 'remove me'")?);
    assert_eq!(
        call(&mut shell, &old).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    shell.apply = true;
    fs::write(&file, b"changed")?;
    assert!(call(&mut shell, &old).is_err());
    assert!(file.exists());
    let fresh = request(call(&mut shell, "rm 'remove me'")?);
    assert_eq!(call(&mut shell, &fresh)?["applied"], true);
    assert!(!file.exists());
    Ok(())
}

#[test]
fn session_continues_after_bad_input_and_stops_before_trailing_commands() -> io::Result<()> {
    let (_temp, mut shell) = fixture(true);
    let input = format!(
        "help get\nget 'unclosed\n{}\nunknown\nls\nquit\nmkdir bad\n",
        "x".repeat(LIMIT + 10)
    );
    let mut out = vec![];
    let mut prompt = vec![];
    let result = interact(&mut shell, input.as_bytes(), &mut out, &mut prompt)?;
    assert_eq!(result["commands"], 5);
    assert_eq!(result["errors"], 3);
    let lines = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines[0]["commands"][0], "get REMOTE_PATH [LOCAL_DIR]");
    assert_eq!(lines[1]["code"], 2);
    assert_eq!(lines[4], json!([]));
    assert!(!shell.remote.path.join("bad").exists());
    assert!(prompt.starts_with(b"SFTP"));
    Ok(())
}
