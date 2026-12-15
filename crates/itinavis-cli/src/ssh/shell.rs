//! Interactive SFTP with one live session and an independent local directory.
//! Only known verbs enter the CLI dispatcher. A path is never a CLI option.
use crate::{address, availability, cli, error_code, invalid, operations};
use itinavis_files::{CopyProgress, Kind, Location};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, IsTerminal, Read, Write},
    path::{Component, Path, PathBuf},
};

#[cfg(test)]
mod tests;

const LIMIT: usize = 16 * 1024;
const HELP: &[(&str, &str)] = &[
    ("help", "[COMMAND]"),
    ("pwd", ""),
    ("lpwd", ""),
    ("cd", "REMOTE_DIR"),
    ("lcd", "LOCAL_DIR"),
    ("ls", "[REMOTE_DIR]"),
    ("lls", "[LOCAL_DIR]"),
    ("stat", "REMOTE_PATH"),
    ("lstat", "LOCAL_PATH"),
    ("get", "REMOTE_PATH [LOCAL_DIR]"),
    ("put", "LOCAL_PATH [REMOTE_DIR]"),
    ("mkdir", "REMOTE_DIR"),
    ("lmkdir", "LOCAL_DIR"),
    ("rename", "REMOTE_PATH NEW_NAME"),
    ("rm", "REMOTE_PATH [--approve TOKEN]"),
    ("chmod", "OCTAL REMOTE_PATH [--approve TOKEN]"),
    ("reconnect", ""),
    ("quit", ""),
];

struct Session {
    uri: String,
    remote: Location,
    local: Location,
    apply: bool,
}

fn folder(location: Location) -> io::Result<Location> {
    if location.source.is_link(&location.path)? {
        return Err(invalid("refusing a symbolic link"));
    }
    if location
        .source
        .transfer_info(&location.path)?
        .is_none_or(|e| e.kind != Kind::Folder)
    {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(location)
}

fn name_ok(name: &str) -> io::Result<()> {
    if name.is_empty() || name.contains("://") || name.chars().any(char::is_control) {
        return Err(invalid(
            "expected a nonempty path on the current connection",
        ));
    }
    Ok(())
}

fn remote(root: &Location, name: &str) -> io::Result<Location> {
    name_ok(name)?;
    if name.contains('\\') {
        return Err(invalid("use / as the remote separator"));
    }
    let mut path = if name.starts_with('/') {
        PathBuf::from("/")
    } else {
        root.path.clone()
    };
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            part => path = root.source.child(&path, part.as_ref())?,
        }
    }
    Ok(root.at(path))
}

fn local(root: &Location, name: &str) -> io::Result<Location> {
    name_ok(name)?;
    let input = Path::new(name);
    if !input.is_absolute() && matches!(input.components().next(), Some(Component::Prefix(_))) {
        return Err(invalid("expected an absolute drive path"));
    }
    let mut path = PathBuf::new();
    for component in root.path.join(input).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            _ => path.push(component.as_os_str()),
        }
    }
    if !path.is_absolute() {
        return Err(invalid("invalid local path"));
    }
    Ok(root.at(path))
}

fn parse(line: &str) -> io::Result<Vec<String>> {
    if line.len() > LIMIT || line.contains('\0') {
        return Err(invalid("invalid or oversized command"));
    }
    // Preserve unquoted drive paths. shlex normally treats every backslash as
    // an escape. Quoted paths retain the normal single/double quote rules.
    let mut escaped = String::with_capacity(line.len());
    let mut quoted = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && quoted != Some('\'') {
            if quoted.is_none()
                && chars
                    .peek()
                    .is_none_or(|n| !n.is_whitespace() && !matches!(*n, '\'' | '"' | '#'))
            {
                escaped.push('\\');
                escaped.push('\\');
            } else {
                escaped.push(c);
                if let Some(next) = chars.next() {
                    escaped.push(next);
                }
            }
        } else {
            if matches!(c, '\'' | '"') {
                if quoted == Some(c) {
                    quoted = None;
                } else if quoted.is_none() {
                    quoted = Some(c);
                }
            }
            if c == '#' && quoted.is_none() {
                escaped.push('\\');
            }
            escaped.push(c);
        }
    }
    shlex::split(&escaped).ok_or_else(|| invalid("unmatched quote, type help for syntax"))
}

impl Session {
    fn help(&self, topic: Option<&str>) -> io::Result<Value> {
        let transfers = availability::available("copy");
        let commands = HELP
            .iter()
            .filter(|(cmd, _)| topic.is_none_or(|name| name == *cmd))
            .filter(|(cmd, _)| transfers || !matches!(*cmd, "get" | "put"))
            .map(|(cmd, usage)| format!("{cmd} {usage}").trim_end().to_owned())
            .collect::<Vec<_>>();
        if commands.is_empty() {
            return Err(invalid("unknown command, type help"));
        }
        let paths = if transfers {
            "Use / remotely and quote spaces. get and put take existing destination folders."
        } else {
            "Use / remotely and quote spaces."
        };
        Ok(json!({"commands":commands,"apply":self.apply,"paths":paths,
            "approval":"rm deletes recursively and permanently. rm and chmod require --apply on startup and --approve TOKEN after review."}))
    }

    fn execute(&mut self, words: &[String]) -> io::Result<Value> {
        let parts = words.iter().map(String::as_str).collect::<Vec<_>>();
        // Interactive commands reuse live endpoints and bypass dispatch.
        if matches!(parts.as_slice(), ["get" | "put", ..]) {
            availability::require_action("copy")?;
        }
        let mut arguments = Vec::new();
        let mut destination = None;
        let (cmd, item) = match parts.as_slice() {
            ["help"] | ["?"] => return self.help(None),
            ["help", name] => return self.help(Some(name)),
            ["pwd"] => {
                return Ok(json!({"path":self.remote.source.display_path(&self.remote.path)}));
            }
            ["lpwd"] => return Ok(json!({"path":self.local.path})),
            ["cd", path] => {
                self.remote = folder(remote(&self.remote, path)?)?;
                return Ok(json!({"path":self.remote.source.display_path(&self.remote.path)}));
            }
            ["lcd", path] => {
                self.local = folder(local(&self.local, path)?)?;
                return Ok(json!({"path":self.local.path}));
            }
            ["reconnect"] => {
                let connection = address::open(&self.uri, false)?;
                self.remote = folder(connection.at(self.remote.path.clone()))?;
                return Ok(
                    json!({"connected":true,"path":self.remote.source.display_path(&self.remote.path)}),
                );
            }
            ["ls"] => ("list", self.remote.clone()),
            ["lls"] => ("list", self.local.clone()),
            ["ls", path] => ("list", remote(&self.remote, path)?),
            ["lls", path] => ("list", local(&self.local, path)?),
            ["stat", path] => ("stat", remote(&self.remote, path)?),
            ["lstat", path] => ("stat", local(&self.local, path)?),
            ["mkdir", path] => ("mkdir", remote(&self.remote, path)?),
            ["lmkdir", path] => ("mkdir", local(&self.local, path)?),
            ["rename", path, name] => {
                name_ok(name)?;
                let item = remote(&self.remote, path)?;
                if self.remote.path.starts_with(&item.path) {
                    return Err(invalid("refusing the current directory or its parent"));
                }
                arguments.extend(["--", "item", *name]);
                ("rename", item)
            }
            ["get", path, rest @ ..] if rest.len() <= 1 => {
                destination = Some(if let Some(dest) = rest.first() {
                    local(&self.local, dest)?
                } else {
                    self.local.clone()
                });
                ("copy", remote(&self.remote, path)?)
            }
            ["put", path, rest @ ..] if rest.len() <= 1 => {
                destination = Some(if let Some(dest) = rest.first() {
                    remote(&self.remote, dest)?
                } else {
                    self.remote.clone()
                });
                ("copy", local(&self.local, path)?)
            }
            ["rm", path, rest @ ..] => {
                self.review(rest, &mut arguments)?;
                let item = remote(&self.remote, path)?;
                if self.remote.path.starts_with(&item.path) {
                    return Err(invalid("refusing the current directory or its parent"));
                }
                ("delete", item)
            }
            ["chmod", mode, path, rest @ ..] => {
                self.review(rest, &mut arguments)?;
                arguments.extend(["--", "item", *mode]);
                ("chmod", remote(&self.remote, path)?)
            }
            _ => return Err(invalid("unknown command or incorrect arguments, type help")),
        };
        if self.apply && matches!(cmd, "mkdir" | "copy" | "rename") {
            arguments.insert(0, "--apply");
        }
        if !matches!(cmd, "rename" | "chmod") {
            arguments.push("item");
        }
        if destination.is_some() {
            arguments.extend(["--to", "destination"]);
        }
        // Never reconstruct a URI from filenames or interpret user text as flags.
        let parsed = cli()
            .try_get_matches_from(["itinavis-cli", cmd].into_iter().chain(arguments))
            .map_err(|_| invalid("invalid command arguments"))?;
        let (_, args) = parsed
            .subcommand()
            .ok_or_else(|| invalid("invalid command"))?;
        operations::run_with(
            cmd,
            args,
            &CopyProgress::default(),
            usize::MAX,
            |key, _| match key {
                "item" => Ok(item.clone()),
                "destination" => destination
                    .clone()
                    .ok_or_else(|| invalid("missing destination")),
                _ => Err(invalid("invalid path argument")),
            },
        )
    }

    fn review<'a>(&self, rest: &[&'a str], args: &mut Vec<&'a str>) -> io::Result<()> {
        match rest {
            [] => Ok(()),
            ["--approve", _] if !self.apply => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "restart sftp with --apply to approve changes",
            )),
            ["--approve", token]
                if token.len() == 64 && token.bytes().all(|c| c.is_ascii_hexdigit()) =>
            {
                args.extend(["--approve", *token]);
                Ok(())
            }
            _ => Err(invalid("expected --approve followed by the reviewed token")),
        }
    }
}

fn interact(
    session: &mut Session,
    mut reader: impl BufRead,
    mut out: impl Write,
    mut prompt: impl Write,
) -> io::Result<Value> {
    writeln!(
        prompt,
        "SFTP · {} · type help for commands",
        if session.apply {
            "changes enabled"
        } else {
            "preview only"
        }
    )?;
    let mut errors = 0u64;
    let mut commands = 0u64;
    loop {
        let cwd = session.remote.source.display_path(&session.remote.path);
        write!(prompt, "sftp {}> ", cwd.escape_debug())?;
        prompt.flush()?;
        let mut bytes = Vec::new();
        if (&mut reader)
            .take(LIMIT as u64 + 2)
            .read_until(b'\n', &mut bytes)?
            == 0
        {
            break;
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        } else if bytes.len() > LIMIT {
            reader.skip_until(b'\n')?;
        }
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        let words = std::str::from_utf8(&bytes)
            .map_err(|_| invalid("expected UTF-8"))
            .and_then(parse);
        let result = match words {
            Ok(words) if words.is_empty() => continue,
            Ok(words)
                if words.len() == 1 && matches!(words[0].as_str(), "exit" | "quit" | "bye") =>
            {
                break;
            }
            Ok(words) => session.execute(&words),
            Err(error) => Err(error),
        };
        commands += 1;
        let response = result.unwrap_or_else(|error| {
            errors += 1;
            json!({"code":error_code(&error),"error":error.to_string()})
        });
        writeln!(out, "{response}")?;
        out.flush()?;
    }
    Ok(json!({"closed":true,"commands":commands,"errors":errors}))
}

pub(super) fn run(uri: &str, apply: bool) -> io::Result<Value> {
    if !uri.starts_with("sftp://") || !io::stdin().is_terminal() {
        return Err(invalid(
            "expected an interactive terminal and an SFTP address",
        ));
    }
    let mut session = Session {
        uri: uri.to_owned(),
        remote: folder(address::open(uri, false)?)?,
        local: address::open(".", false)?,
        apply,
    };
    interact(
        &mut session,
        io::stdin().lock(),
        io::stdout().lock(),
        io::stderr().lock(),
    )
}
