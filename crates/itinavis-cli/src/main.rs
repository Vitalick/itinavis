mod address;
mod analysis;
mod api;
mod availability;
mod job;
mod operations;
mod ssh;
mod watch;

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use itinavis_cli::{Mode, Plan, Side, SyncOptions, compare};
use itinavis_files::CopyProgress;
use jiff::Timestamp;
use job::{Job, Repeat, Schedule};
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
    process::ExitCode,
};

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}
fn flag(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .help(help)
        .action(ArgAction::SetTrue)
}
fn required(name: &'static str) -> Arg {
    Arg::new(name).required(true)
}
fn approval(cmd: Command) -> Command {
    cmd.arg(flag("apply", "Apply non-destructive changes").conflicts_with("approve"))
        .arg(
            Arg::new("approve")
                .long("approve")
                .value_name("TOKEN")
                .help("Apply exactly this reviewed plan, including replacements and deletes"),
        )
}

fn cli() -> Command {
    let mut command=Command::new("itinavis-cli")
        .version(env!("CARGO_PKG_VERSION"))
        .about("File operations and synchronization. All output is JSON. Review changes before applying.")
        .arg(Arg::new("workspace").long("workspace").value_name("DIRECTORY").global(true).conflicts_with("portable"))
        .arg(flag("portable","Use the portable profile beside the application").global(true))
        .subcommand_required(true)
        .subcommand(api::command())
        .subcommand(Command::new("plugins").about("List installed modules, dependencies and load errors"))
        .subcommand(analysis::command("analyze"))
        .subcommand(analysis::command("search"))
        .subcommand(Command::new("exec").about("Run one explicit SSH command on sftp://user@host with no PTY")
            .arg(required("target")).arg(required("command"))
            .arg(flag("apply","Send this command to the specified target"))
            .arg(Arg::new("timeout").long("timeout").value_parser(value_parser!(u64).range(1..=86400)).default_value("30")))
        .subcommand(Command::new("key").about("Read the SHA-256 fingerprint of an SSH public key").arg(required("path")))
        .subcommand(Command::new("sftp").about("Open an interactive SFTP session").arg(required("path"))
            .arg(flag("apply","Apply transfers, mkdir and rename. Deletion and chmod also require a reviewed token.")))
        .subcommand(Command::new("list").about("List a folder").arg(required("path")))
        .subcommand(Command::new("stat").about("Show item metadata").arg(required("path")))
        .subcommand(approval(Command::new("run").about("Review or run a saved job").arg(required("job"))
            .arg(flag("watch","Recompare local folders after changes").conflicts_with_all(["due","approve"]))
            .arg(Arg::new("cancel-file").long("cancel-file").value_name("PATH").help("Stop when this file appears"))
            .arg(flag("due","Only run a scheduled job if it is due"))))
        .subcommand(approval(Command::new("delete").about("Preview deletion or apply with a review token").arg(required("path"))))
        .subcommand(approval(Command::new("rename").about("Rename without replacement").arg(required("path")).arg(required("name"))))
        .subcommand(approval(Command::new("mkdir").about("Create one directory").arg(required("path"))))
        .subcommand(approval(Command::new("chmod").about("Set Unix access mode, in octal").arg(required("path")).arg(required("permissions"))));
    for operation in ["copy", "move"] {
        command = command.subcommand(approval(
            Command::new(operation)
                .about("Transfer one or more items without replacing targets")
                .arg(required("from").num_args(1..))
                .arg(required("to").long("to").value_name("FOLDER")),
        ))
    }
    for operation in ["compare", "sync"] {
        let cmd = Command::new(operation)
            .about(if operation == "compare" {
                "Preview changes or save a job"
            } else {
                "Preview by default. Apply only after review"
            })
            .arg(required("left"))
            .arg(required("right"))
            .arg(
                Arg::new("mode")
                    .long("mode")
                    .default_value("push")
                    .value_parser(["push", "pull", "both", "mirror", "mirror-pull"]),
            )
            .arg(Arg::new("include").long("include").value_name("MASKS"))
            .arg(Arg::new("exclude").long("exclude").value_name("MASKS"))
            .arg(
                Arg::new("depth")
                    .long("depth")
                    .value_parser(value_parser!(usize)),
            )
            .arg(
                Arg::new("tolerance")
                    .long("tolerance")
                    .value_parser(value_parser!(u32)),
            )
            .arg(flag(
                "checksum",
                "Compare file contents with SHA-256, reading both sides",
            ))
            .arg(flag("hidden", "Include hidden and system entries"))
            .arg(
                Arg::new("skip")
                    .long("skip")
                    .value_name("RELATIVE_PATH")
                    .action(ArgAction::Append),
            )
            .arg(
                Arg::new("prefer-left")
                    .long("prefer-left")
                    .value_name("RELATIVE_PATH")
                    .action(ArgAction::Append),
            )
            .arg(
                Arg::new("prefer-right")
                    .long("prefer-right")
                    .value_name("RELATIVE_PATH")
                    .action(ArgAction::Append),
            );
        command = command.subcommand(if operation == "sync" {
            approval(cmd)
        } else {
            cmd.arg(Arg::new("save").long("save").value_name("JOB"))
                .arg(
                    Arg::new("at")
                        .long("at")
                        .value_name("ZONED_TIME")
                        .requires("save"),
                )
                .arg(
                    Arg::new("repeat")
                        .long("repeat")
                        .requires("at")
                        .value_parser(["once", "daily", "weekly", "monthly"]),
                )
        });
    }
    command
}

fn value<'a>(args: &'a ArgMatches, name: &str) -> &'a str {
    args.get_one::<String>(name)
        .map(String::as_str)
        .unwrap_or_default()
}

fn job_from_args(args: &ArgMatches, save: bool) -> io::Result<Job> {
    let mode = match value(args, "mode") {
        "pull" => Mode::Pull,
        "both" => Mode::Both,
        "mirror" => Mode::Mirror,
        "mirror-pull" => Mode::MirrorPull,
        _ => Mode::Push,
    };
    let mut options = SyncOptions {
        mode,
        include: value(args, "include").to_owned(),
        exclude: value(args, "exclude").to_owned(),
        checksum: args.get_flag("checksum"),
        include_hidden: args.get_flag("hidden"),
        depth: args.get_one::<usize>("depth").copied(),
        tolerance_secs: args
            .get_one::<u32>("tolerance")
            .copied()
            .unwrap_or_default(),
        ..Default::default()
    };
    for key in ["skip", "prefer-left", "prefer-right"] {
        for raw in args.get_many::<String>(key).into_iter().flatten() {
            let relative = PathBuf::from(raw);
            if raw.is_empty()
                || relative
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_)))
            {
                return Err(invalid("expected a relative path"));
            }
            if key == "skip" {
                options.omit.insert(relative);
            } else {
                let side = if key == "prefer-left" {
                    Side::Left
                } else {
                    Side::Right
                };
                if options.prefer.insert(relative, side).is_some() {
                    return Err(invalid("duplicate path rule"));
                }
            }
        }
    }
    let schedule = if save && args.contains_id("at") {
        Some(Schedule {
            start: value(args, "at").to_owned(),
            repeat: match value(args, "repeat") {
                "daily" => Repeat::Daily,
                "weekly" => Repeat::Weekly,
                "monthly" => Repeat::Monthly,
                _ => Repeat::Once,
            },
        })
    } else {
        None
    };
    Ok(Job {
        version: 1,
        left: address::absolute(value(args, "left"))?,
        right: address::absolute(value(args, "right"))?,
        options,
        schedule,
    })
}

fn approved(args: &ArgMatches, token: &str, danger: bool) -> io::Result<bool> {
    if args.contains_id("approve") {
        if value(args, "approve") != token {
            return Err(invalid("preview changed, review a new token"));
        }
        return Ok(true);
    }
    if danger && args.get_flag("apply") {
        return Err(invalid(
            "this plan requires --approve with the reviewed token",
        ));
    }
    Ok(args.get_flag("apply"))
}

fn run_job(
    job: &Job,
    preview: bool,
    args: &ArgMatches,
    progress: &CopyProgress,
    max_rows: usize,
) -> io::Result<Value> {
    let l = address::open(&job.left, false)?;
    let r = address::open(&job.right, false)?;
    let plan = compare(l, r, job.options.clone(), progress)?;
    if plan.rows().len() > max_rows {
        return Err(invalid("too many changes for a single response"));
    }
    let danger = plan
        .rows()
        .iter()
        .any(|r| r.action.replaces() || r.action.deletes());
    if !preview && approved(args, plan.token(), danger)? {
        let count = plan.apply(progress)?;
        return Ok(
            json!({"applied":true,"completed":count,"bytes":plan.bytes(),"token":plan.token()}),
        );
    }
    Ok(summary(&plan, job))
}
fn summary(plan: &Plan, job: &Job) -> Value {
    json!({"left":job.left,"right":job.right,"mode":plan.options().mode,"bytes":plan.bytes(),"applied":false,"token":plan.token(),"conflicts":plan.has_conflicts(),"changes":plan.rows()})
}

fn configure(args: &ArgMatches) -> io::Result<()> {
    let workspace = if let Some(path) = args.get_one::<String>("workspace") {
        Some(std::path::absolute(path)?)
    } else if args.get_flag("portable") {
        Some(itinavis_config::portable_dir()?)
    } else {
        None
    };
    itinavis_config::configure_workspace(workspace)?;
    let protection = itinavis_config::Protection::current()?;
    if protection.required()? {
        use std::io::IsTerminal;
        if !io::stdin().is_terminal() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "this workspace needs an interactive terminal to unlock settings",
            ));
        }
        let password =
            zeroize::Zeroizing::new(rpassword::prompt_password("Itinavis master password: ")?);
        protection.unlock(&password)?;
    }
    Ok(())
}

fn dispatch(
    cmd: &str,
    args: &ArgMatches,
    p: &CopyProgress,
    scan: itinavis_analysis::Scan,
    max_rows: usize,
) -> io::Result<Value> {
    p.checkpoint()?;
    availability::check(cmd, args)?;
    match cmd {
        "plugins" => Ok(json!({"plugins": itinavis_plugins::registry().entries()})),
        "key" | "exec" | "sftp" => ssh::run(cmd, args),
        "analyze" | "search" => analysis::run(cmd, args, scan),
        "compare" | "sync" => {
            let preview = cmd == "compare";
            let job = job_from_args(args, preview)?;
            let result = run_job(&job, preview, args, p, max_rows)?;
            if preview && args.contains_id("save") {
                job.save(Path::new(value(args, "save")))?;
            }
            Ok(result)
        }
        "run" => {
            let path = Path::new(value(args, "job"));
            let (job, _lock) = Job::load(path)?;
            let now = Timestamp::now();
            let scheduled = args.get_flag("due");
            if scheduled && job.due(path, now)?.is_none() {
                return Ok(json!({"applied":false,"status":"not-due"}));
            }
            let mut result = watch::execute(&job, args)?;
            if scheduled && let Some(n) = result["completed"].as_u64() {
                result["schedule"] = serde_json::to_value(job.record(path, now, n)?)?;
            }
            Ok(result)
        }
        _ => operations::run(cmd, args, p, max_rows),
    }
}

fn error_code(error: &io::Error) -> u8 {
    use io::ErrorKind::*;
    if error.to_string().starts_with("completed ") {
        return 7;
    }
    match error.kind() {
        InvalidInput => 2,
        PermissionDenied => 3,
        NotFound => 4,
        AlreadyExists | InvalidData => 5,
        ConnectionAborted | Interrupted => 6,
        WouldBlock => 8,
        _ => 1,
    }
}

fn result_code(cmd: &str, value: &Value) -> u8 {
    if matches!(cmd, "analyze" | "search") && value["complete"] == false {
        7
    } else if cmd == "exec" && value["status"].as_u64().is_some_and(|s| s != 0) {
        9
    } else {
        0
    }
}

fn main() -> ExitCode {
    itinavis_network_tls::install();
    if itinavis_plugins::compat::supported() {
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(std::ffi::OsStr::new("--itinavis-compat")) {
            let Some(id) = args
                .next()
                .and_then(|v| v.into_string().ok())
                .filter(|_| args.next().is_none())
            else {
                return ExitCode::from(2);
            };
            return ExitCode::from(itinavis_plugins::compat::run_worker(&id).unwrap_or(3));
        }
    }
    let parsed = match cli().try_get_matches() {
        Ok(args) => args,
        Err(err) if !err.use_stderr() => {
            let _ = err.print();
            return ExitCode::SUCCESS;
        }
        Err(_) => {
            println!(
                "{}",
                json!({"error":"invalid arguments, see --help","code":2})
            );
            return ExitCode::from(2);
        }
    };
    let Some((cmd, args)) = parsed.subcommand() else {
        return ExitCode::from(2);
    };
    let result = configure(args).and_then(|()| {
        itinavis_plugins::registry();
        if cmd == "api" {
            return api::run(args);
        }
        let value = dispatch(
            cmd,
            args,
            &CopyProgress::default(),
            itinavis_analysis::Scan::default(),
            usize::MAX,
        )?;
        println!("{value}");
        Ok(result_code(cmd, &value))
    });
    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let code = error_code(&error);
            println!("{}", json!({"error":error.to_string(),"code":code}));
            ExitCode::from(code)
        }
    }
}
