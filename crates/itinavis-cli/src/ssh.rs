use super::{address, invalid, operations::details, value};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use clap::ArgMatches;
use itinavis_files::{
    CopyProgress, Kind, Location,
    transfer::{Action, Manifest},
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, IsTerminal},
    path::Path,
    time::Duration,
};

pub(super) fn run(cmd: &str, args: &ArgMatches) -> io::Result<Value> {
    let path = || value(args, "path");
    match cmd {
        "key" => {
            let fingerprint = itinavis_ssh::public_key_fingerprint(Path::new(path()))
                .map_err(|_| invalid("expected a readable OpenSSH public key"))?;
            Ok(json!({"fingerprint":fingerprint}))
        }
        "exec" => {
            let target = value(args, "target");
            address::validate(target)?;
            if target
                .strip_prefix("sftp://")
                .is_none_or(|authority| authority.contains('/'))
            {
                return Err(invalid("expected sftp://user@host[:port] without a path"));
            }
            if !args.get_flag("apply") {
                return Ok(json!({"target":target,"applied":false,"command":"exec"}));
            }
            let timeout =
                Duration::from_secs(args.get_one::<u64>("timeout").copied().unwrap_or(30));
            let out = address::connect_ssh(target)?
                .execute(value(args, "command"), timeout)
                .map_err(|_| {
                    io::Error::other(
                        "SSH exec failed or timed out, check the remote result before retrying",
                    )
                })?;
            Ok(json!({"applied":true,"target":target,"status":out.status,
                "stdout_base64":STANDARD.encode(out.stdout),"stderr_base64":STANDARD.encode(out.stderr)}))
        }
        "sftp" => shell(path(), args.get_flag("apply")),
        _ => Err(invalid("unknown SSH command")),
    }
}

fn shell(uri: &str, write: bool) -> io::Result<Value> {
    if !uri.starts_with("sftp://") || !io::stdin().is_terminal() {
        return Err(invalid(
            "expected an interactive terminal and an SFTP address",
        ));
    }
    let mut root = address::open(uri, false)?;
    eprintln!(
        "Commands: pwd, ls, cd PATH, stat PATH, get PATH LOCAL_DIR, put LOCAL_FILE, reconnect, quit"
    );
    for line in io::stdin().lock().lines() {
        let Some(words) = shlex::split(&line?) else {
            println!("{}", json!({"error":"unmatched quote"}));
            continue;
        };
        let args = words.iter().map(String::as_str).collect::<Vec<_>>();
        let result = match &args[..] {
            [] => continue,
            ["quit"] | ["exit"] => break,
            ["reconnect"] => address::open(uri, false).map(|location| {
                root = location;
                json!({"connected":true})
            }),
            line => command(&mut root, line, write),
        };
        println!(
            "{}",
            result.unwrap_or_else(|err| json!({"error":err.to_string()}))
        );
    }
    Ok(json!({"closed":true}))
}

fn remote(root: &Location, name: &str) -> io::Result<Location> {
    let mut path = if name.starts_with('/') {
        "/".into()
    } else {
        root.path.clone()
    };
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            name => path = root.source.child(&path, name.as_ref())?,
        }
    }
    Ok(root.at(path))
}

fn command(root: &mut Location, args: &[&str], write: bool) -> io::Result<Value> {
    match args {
        ["pwd"] => Ok(json!({"path":root.source.display_path(&root.path)})),
        ["ls"] => Ok(Value::Array(
            root.source
                .list_tree(&root.path)?
                .iter()
                .map(|e| details(root, e))
                .collect(),
        )),
        ["cd" | "stat", name] => {
            let item = remote(root, name)?;
            let info = item
                .source
                .transfer_info(&item.path)?
                .ok_or(io::ErrorKind::NotFound)?;
            if args[0] == "cd" {
                if info.kind != Kind::Folder || item.source.is_link(&item.path)? {
                    return Err(invalid("expected a directory"));
                }
                root.path = item.path;
            }
            Ok(details(root, &info))
        }
        ["get", name, folder] if write && !folder.contains("://") => {
            copy(remote(root, name)?, address::open(folder, false)?)
        }
        ["put", name] if write && !name.contains("://") => {
            copy(address::open(name, true)?, root.clone())
        }
        ["put" | "get", ..] if !write => Err(invalid("transfers require sftp --apply")),
        _ => Err(invalid("invalid SFTP command")),
    }
}

fn copy(source: Location, dest: Location) -> io::Result<Value> {
    let info = source
        .source
        .transfer_info(&source.path)?
        .ok_or(io::ErrorKind::NotFound)?;
    let parent = source
        .path
        .parent()
        .ok_or_else(|| invalid("refusing a storage root"))?;
    let progress = CopyProgress::default();
    let plan = Manifest::scan(source.at(parent.to_owned()), vec![info], &progress)?;
    let options = itinavis_cli::transfer_options(Some(&dest));
    plan.execute(Action::Copy, Some(&dest), &options, &progress)?;
    let (files, folders) = progress.completed();
    Ok(json!({"files":files,"folders":folders}))
}
