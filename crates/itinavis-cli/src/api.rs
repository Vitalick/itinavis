//! A process-local JSON Lines adapter. A single worker executes operations
//! in order. The stdin reader remains available to cancel active or queued IDs.
use super::{availability, cli, dispatch, error_code, flag, invalid, result_code, watch};
use clap::{Arg, ArgMatches, Command, parser::ValueSource};
use itinavis_analysis::Scan;
use itinavis_files::CopyProgress;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

const MAX_LINE: usize = 64 * 1024;
const MAX_REPLY: usize = 8 * 1024 * 1024;
const MAX_CALLS: usize = 4096;
const MAX_ARGS: usize = 64;
const MAX_ROWS: usize = 5000;
const MAX_SCRIPT: u64 = 4 * 1024 * 1024;
const MAX_SCRIPT_CALLS: usize = 128;
const MAX_PENDING: usize = 32;
const METHODS: &[&str] = &[
    "list", "stat", "search", "analyze", "compare", "sync", "mkdir", "copy", "move", "rename",
    "delete", "chmod", "plugins",
];

pub fn command() -> Command {
    Command::new("api")
        .about("JSON Lines requests on standard input or from a trusted file")
        .arg(
            Arg::new("file")
                .long("file")
                .value_name("SCRIPT")
                .help("Validate a complete local JSON Lines file and execute it in order"),
        )
        .arg(
            Arg::new("cancel-file")
                .long("cancel-file")
                .requires("file")
                .value_name("PATH")
                .help("Cancel the script when this file appears"),
        )
        .arg(flag("allow-write", "Permit --apply in requests"))
        .arg(
            flag(
                "allow-reviewed",
                "Permit --approve with a matching review token",
            )
            .requires("allow-write"),
        )
        .arg(flag(
            "allow-remote",
            "Permit remote URLs and network shares",
        ))
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(untagged)]
enum Id {
    Number(u64),
    Text(String),
}
impl Id {
    fn valid(&self) -> bool {
        match self {
            Self::Number(_) => true,
            Self::Text(s) => {
                (1..=64).contains(&s.len())
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: Id,
    method: String,
    #[serde(default)]
    args: Vec<String>,
    target: Option<Id>,
}

#[derive(Clone, Copy, Serialize)]
struct Policy {
    write: bool,
    reviewed: bool,
    remote: bool,
}
impl Policy {
    fn capabilities(&self) -> Value {
        let methods: Vec<_> = METHODS
            .iter()
            .copied()
            .filter(|m| availability::available(m))
            .collect();
        json!({"version":1,"methods":methods,"controls":["capabilities","cancel","status"],"permissions":self,
            "analysis_details":availability::require_action("analyze").is_ok(),
            "limits":{"line_bytes":MAX_LINE,"reply_bytes":MAX_REPLY,"arguments":MAX_ARGS,"rows":MAX_ROWS,
            "pending":MAX_PENDING,"requests":MAX_CALLS,"script_bytes":MAX_SCRIPT,"script_requests":MAX_SCRIPT_CALLS}})
    }

    fn validate(&self, request: Request) -> io::Result<Call> {
        let Request {
            id,
            method,
            mut args,
            target,
        } = request;
        if !id.valid() || args.len() > MAX_ARGS || args.iter().any(|arg| arg.contains('\0')) {
            return Err(invalid("invalid id or arguments"));
        }
        if let Some(target) = target {
            if !target.valid()
                || !args.is_empty()
                || !matches!(method.as_str(), "status" | "cancel")
            {
                return Err(invalid("unexpected target"));
            }
            return Ok(Call {
                id,
                action: Action::Control {
                    target,
                    cancel: method == "cancel",
                },
            });
        }
        if method == "capabilities" && args.is_empty() {
            return Ok(Call {
                id,
                action: Action::Capabilities,
            });
        }
        if !METHODS.contains(&method.as_str()) {
            return Err(invalid("method is not allowed"));
        }
        let reports = matches!(method.as_str(), "analyze" | "search");
        if reports
            && !args
                .iter()
                .any(|s| s == "--limit" || s.starts_with("--limit="))
        {
            args.splice(0..0, ["--limit".to_owned(), "1000".to_owned()]);
        }
        let mut parsed = cli()
            .try_get_matches_from(
                ["itinavis-cli", &method]
                    .into_iter()
                    .chain(args.iter().map(String::as_str)),
            )
            .map_err(|_| invalid("invalid method arguments"))?;
        let (parsed_method, params) = parsed
            .remove_subcommand()
            .ok_or_else(|| invalid("missing method"))?;
        if parsed_method != method {
            return Err(invalid("invalid method"));
        }
        // Validate the parsed flags, including --name=value forms. No nested
        // process launch, job loading, workspace change or export is allowed.
        for key in params.ids() {
            let name = key.as_str();
            if params.value_source(name) != Some(ValueSource::CommandLine) {
                continue;
            }
            let permitted = match name {
                "apply" => self.write,
                "approve" => self.reviewed && self.write,
                "path" | "name" | "permissions" | "from" | "to" | "roots" | "left" | "right"
                | "mode" | "depth" | "include" | "exclude" | "skip" | "prefer-left"
                | "prefer-right" | "checksum" | "hidden" | "tolerance" | "extension" | "kind"
                | "min-bytes" | "max-bytes" | "since" | "before" | "limit" => true,
                _ => false,
            };
            if !permitted {
                return Err(denied("option is not allowed in this session"));
            }
        }
        if !self.remote
            && args.iter().any(|s| {
                let path = s
                    .split_once('=')
                    .filter(|(flag, _)| flag.starts_with("--"))
                    .map_or(s.as_str(), |(_, value)| value);
                s.contains("://")
                    || path.starts_with(['/', '\\']) && path[1..].starts_with(['/', '\\'])
            })
        {
            return Err(denied("remote addresses require --allow-remote"));
        }
        if reports {
            let count = params
                .get_many::<String>("roots")
                .into_iter()
                .flatten()
                .count();
            if params
                .get_one::<usize>("limit")
                .is_none_or(|limit| limit.saturating_mul(count) > MAX_ROWS)
            {
                return Err(invalid("reduce the per-root --limit or number of roots"));
            }
        }
        availability::check(&method, &params)?;
        Ok(Call {
            id,
            action: Action::Operation { method, params },
        })
    }
}

fn denied(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}
struct Call {
    id: Id,
    action: Action,
}
enum Action {
    Capabilities,
    Control { target: Id, cancel: bool },
    Operation { method: String, params: ArgMatches },
}
#[derive(Default)]
struct Job {
    progress: CopyProgress,
    scan: Scan,
    running: AtomicBool,
}
impl Job {
    fn cancel(&self) {
        self.progress.cancel();
        self.scan.cancel();
    }
    fn status(&self) -> Value {
        let (done, total) = self.progress.bytes();
        let scan = self.scan.progress();
        json!({"running":self.running.load(Ordering::Acquire),"cancel_requested":self.progress.cancelled(),"bytes":done,"total":total,"scanned_files":scan.files,"scanned_folders":scan.folders})
    }
}
type Active = Mutex<HashMap<Id, Arc<Job>>>;

#[derive(Serialize)]
struct Reply<'a> {
    id: Option<&'a Id>,
    code: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}
struct Limited(Vec<u8>);
impl Write for Limited {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > MAX_REPLY {
            return Err(invalid("reply too large"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn reply(id: Option<&Id>, method: &str, result: io::Result<Value>) -> io::Result<u8> {
    let mut response = match result {
        Ok(value) => Reply {
            id,
            code: result_code(method, &value),
            result: Some(value),
            error: None,
        },
        Err(e) => Reply {
            id,
            code: error_code(&e),
            result: None,
            error: Some(e.to_string()),
        },
    };
    let mut buffer = Limited(Vec::new());
    if serde_json::to_writer(&mut buffer, &response).is_err() {
        buffer.0.clear();
        response = Reply {
            id,
            code: 2,
            result: None,
            error: Some("response too large, narrow the request".into()),
        };
        serde_json::to_writer(&mut buffer, &response)?;
    }
    buffer.0.push(b'\n');
    let mut stdout = io::stdout().lock();
    stdout.write_all(&buffer.0)?;
    stdout.flush()?;
    Ok(response.code)
}

fn execute(call: &Call, policy: Policy, job: &Job, cancel: Option<&Path>) -> io::Result<u8> {
    match &call.action {
        Action::Capabilities => reply(Some(&call.id), "", Ok(policy.capabilities())),
        Action::Control { .. } => reply(
            Some(&call.id),
            "",
            Err(invalid("control requests require stdin")),
        ),
        Action::Operation { method, params } => {
            job.running.store(true, Ordering::Release);
            let result = watch::cancellable(
                cancel,
                || job.cancel(),
                || dispatch(method, params, &job.progress, job.scan.clone(), MAX_ROWS),
            );
            reply(Some(&call.id), method, result)
        }
    }
}

fn control(active: &Active, target: &Id, cancel: bool) -> io::Result<Value> {
    let job = active
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(target)
        .cloned()
        .ok_or(io::ErrorKind::NotFound)?;
    if cancel {
        job.cancel();
    }
    Ok(job.status())
}

fn script(path: &Path, policy: Policy, cancel: Option<&Path>) -> io::Result<u8> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.is_symlink() || metadata.len() > MAX_SCRIPT {
        return Err(invalid("expected a regular script file of at most 4 MiB"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_SCRIPT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SCRIPT || bytes.is_empty() {
        return Err(invalid("invalid script size"));
    }
    let mut ids = HashSet::new();
    let mut calls = Vec::new();
    let mut reader = &bytes[..];
    while let Some(request) = read(&mut reader)? {
        if calls.len() == MAX_SCRIPT_CALLS {
            return Err(invalid("too many script calls"));
        }
        let request = request?;
        if !request.id.valid() {
            return Err(invalid("invalid request id"));
        }
        let id = request.id.clone();
        if !ids.insert(id.clone()) {
            return reply(Some(&id), "", Err(invalid("duplicate request id")));
        }
        match policy.validate(request) {
            Ok(call) if !matches!(call.action, Action::Control { .. }) => calls.push(call),
            Ok(_) => {
                return reply(
                    Some(&id),
                    "",
                    Err(invalid("control requests require stdin")),
                );
            }
            Err(error) => return reply(Some(&id), "", Err(error)),
        }
    }
    for call in &calls {
        let code = execute(call, policy, &Job::default(), cancel)?;
        if code != 0 {
            return Ok(code);
        }
    }
    Ok(0)
}

fn read(reader: &mut impl BufRead) -> io::Result<Option<io::Result<Request>>> {
    let mut bytes = Vec::new();
    let n = reader
        .take(MAX_LINE as u64 + 2)
        .read_until(b'\n', &mut bytes)?;
    if n == 0 {
        return Ok(None);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    if bytes.len() > MAX_LINE {
        return Err(invalid("request exceeds 64 KiB"));
    }
    Ok(Some(
        serde_json::from_slice(&bytes).map_err(|_| invalid("invalid JSON Lines request")),
    ))
}

fn stream(policy: Policy) -> io::Result<u8> {
    let active = Active::default();
    let (queue, work) = mpsc::sync_channel::<(Call, Arc<Job>)>(MAX_PENDING);
    thread::scope(|scope| {
        let state = &active;
        let worker = scope.spawn(move || -> io::Result<()> {
            for (call, job) in work {
                let result = execute(&call, policy, &job, None);
                state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&call.id);
                result?;
            }
            Ok(())
        });
        let result = (|| -> io::Result<()> {
            let mut reader = BufReader::new(io::stdin().lock());
            let mut seen = HashSet::new();
            let mut count = 0usize;
            while let Some(request) = read(&mut reader)? {
                count += 1;
                if count > MAX_CALLS {
                    return Err(invalid("request limit reached"));
                }
                let request = match request {
                    Ok(request) if request.id.valid() => request,
                    _ => {
                        reply(None, "", Err(invalid("invalid JSON Lines request")))?;
                        continue;
                    }
                };
                let id = request.id.clone();
                if !seen.insert(id.clone()) {
                    reply(Some(&id), "", Err(invalid("duplicate request id")))?;
                    continue;
                }
                let call = match policy.validate(request) {
                    Ok(call) => call,
                    Err(error) => {
                        reply(Some(&id), "", Err(error))?;
                        continue;
                    }
                };
                match &call.action {
                    Action::Control { target, cancel } => {
                        reply(Some(&id), "", control(&active, target, *cancel))?;
                    }
                    Action::Capabilities => {
                        reply(Some(&id), "", Ok(policy.capabilities()))?;
                    }
                    Action::Operation { .. } => {
                        let job = Arc::new(Job::default());
                        let mut pending = active.lock().unwrap_or_else(|e| e.into_inner());
                        if pending.len() >= MAX_PENDING {
                            drop(pending);
                            reply(
                                Some(&id),
                                "",
                                Err(io::Error::new(
                                    io::ErrorKind::WouldBlock,
                                    "request queue is full",
                                )),
                            )?;
                            continue;
                        }
                        pending.insert(id, job.clone());
                        queue
                            .try_send((call, job))
                            .map_err(|_| io::ErrorKind::BrokenPipe)?;
                    }
                }
            }
            Ok(())
        })();
        if result.is_err() {
            for job in active.lock().unwrap_or_else(|e| e.into_inner()).values() {
                job.cancel();
            }
        }
        drop(queue);
        worker
            .join()
            .map_err(|_| io::Error::other("API worker stopped"))??;
        result?;
        Ok(0)
    })
}

pub fn run(args: &ArgMatches) -> io::Result<u8> {
    let policy = Policy {
        write: args.get_flag("allow-write"),
        reviewed: args.get_flag("allow-reviewed"),
        remote: args.get_flag("allow-remote"),
    };
    let result = if let Some(path) = args.get_one::<String>("file") {
        script(
            Path::new(path),
            policy,
            args.get_one::<String>("cancel-file").map(Path::new),
        )
    } else {
        stream(policy)
    };
    match result {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(1),
        Err(e) => reply(None, "", Err(e)),
        ok => ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_budget_counts_bytes_before_writing() {
        let mut output = Limited(vec![b'x'; MAX_REPLY - 2]);
        output.write_all("я".as_bytes()).unwrap();
        assert!(output.write_all(b"more").is_err());
        assert_eq!(output.0.len(), MAX_REPLY);
    }

    #[test]
    fn one_full_crlf_frame_preserves_the_next_call() {
        let mut line = br#"{"id":1,"method":"capabilities"}"#.to_vec();
        line.resize(MAX_LINE, b' ');
        line.extend_from_slice(b"\r\n{\"id\":2,\"method\":\"capabilities\"}\n");
        let mut input = &line[..];
        assert_eq!(
            read(&mut input).unwrap().unwrap().unwrap().id,
            Id::Number(1)
        );
        assert_eq!(
            read(&mut input).unwrap().unwrap().unwrap().id,
            Id::Number(2)
        );
        assert!(read(&mut input).unwrap().is_none());
    }
}
