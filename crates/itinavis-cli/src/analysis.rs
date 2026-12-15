//! Multi-root analysis and search share one immutable snapshot per tree.
use super::{address, invalid, required, value, watch};
use clap::{Arg, ArgMatches, Command, value_parser};
use itinavis_analysis::{
    Analyzer, FolderSize, Report, Scan, Snapshots,
    search::{Index, Query},
};
use itinavis_files::{Kind, LocalFiles, Location};
use jiff::Timestamp;
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Write},
    path::Path,
    sync::Arc,
    time::SystemTime,
};

pub fn command(name: &'static str) -> Command {
    let cmd = Command::new(name)
        .about(if name == "search" {
            "Search files and folders by name, size and date"
        } else {
            "Report logical bytes for one or more folder trees"
        })
        .arg(required("roots").num_args(1..))
        .arg(
            Arg::new("limit")
                .long("limit")
                .value_parser(value_parser!(usize))
                .help("Maximum rows per root, largest items first"),
        )
        .arg(
            Arg::new("depth")
                .long("depth")
                .value_parser(value_parser!(usize))
                .help("Maximum relative depth shown, 0 for totals"),
        )
        .arg(
            Arg::new("cancel-file")
                .long("cancel-file")
                .value_name("PATH"),
        )
        .arg(
            Arg::new("export")
                .long("export")
                .value_name("FILE")
                .help("Write the report to a new JSON or CSV file"),
        )
        .arg(
            Arg::new("format")
                .long("format")
                .value_parser(["json", "csv"])
                .requires("export"),
        );
    if name == "analyze" {
        return cmd;
    }
    cmd.arg(Arg::new("name").long("name"))
        .arg(Arg::new("extension").long("extension").alias("ext"))
        .arg(Arg::new("path").long("path"))
        .arg(
            Arg::new("kind")
                .long("kind")
                .value_parser(["file", "folder"]),
        )
        .arg(
            Arg::new("min-bytes")
                .long("min-bytes")
                .value_parser(value_parser!(u64)),
        )
        .arg(
            Arg::new("max-bytes")
                .long("max-bytes")
                .value_parser(value_parser!(u64)),
        )
        .arg(Arg::new("since").long("since").value_name("ISO_TIMESTAMP"))
        .arg(
            Arg::new("before")
                .long("before")
                .value_name("ISO_TIMESTAMP"),
        )
}

fn query(args: &ArgMatches) -> io::Result<Query> {
    let date = |key: &str| {
        args.get_one::<String>(key)
            .map(|s| {
                s.parse::<Timestamp>()
                    .map(SystemTime::from)
                    .map_err(|_| invalid("expected a timestamp with UTC offset"))
            })
            .transpose()
    };
    let q = Query {
        name: value(args, "name").to_owned(),
        extension: value(args, "extension").to_owned(),
        path: value(args, "path").to_owned(),
        min_bytes: args.get_one::<u64>("min-bytes").copied(),
        max_bytes: args.get_one::<u64>("max-bytes").copied(),
        kind: match value(args, "kind") {
            "file" => Some(Kind::File),
            "folder" => Some(Kind::Folder),
            _ => None,
        },
        modified_since: date("since")?,
        modified_before: date("before")?,
    };
    if q.min_bytes
        .zip(q.max_bytes)
        .is_some_and(|(min, max)| min > max)
        || q.modified_since
            .zip(q.modified_before)
            .is_some_and(|(min, max)| min >= max)
    {
        return Err(invalid("invalid size or date interval"));
    }
    Ok(q)
}

#[derive(Serialize)]
struct Group {
    #[serde(flatten)]
    summary: Value,
    rows: Rows,
}

#[derive(Default)]
struct Rows {
    source: Option<Arc<Report>>,
    base: usize,
    ids: Vec<usize>,
}

#[derive(Serialize)]
struct Row {
    path: String,
    kind: &'static str,
    bytes: u64,
    modified: Option<String>,
    hidden: bool,
    system: bool,
    complete: bool,
}
impl Rows {
    fn iter(&self) -> impl Iterator<Item = Row> + '_ {
        self.source.iter().flat_map(move |report| {
            self.ids.iter().map(move |&id| {
                let item = &report.nodes[id];
                Row {
                    path: report
                        .path_below(self.base, id)
                        .to_string_lossy()
                        .into_owned(),
                    kind: match item.kind {
                        Kind::File => "file",
                        Kind::Folder => "folder",
                        Kind::Other => "other",
                    },
                    bytes: item.bytes,
                    modified: item
                        .modified
                        .and_then(|t| Timestamp::try_from(t).ok())
                        .map(|t| t.to_string()),
                    hidden: item.hidden,
                    system: item.system,
                    complete: item.complete,
                }
            })
        })
    }
}
impl Serialize for Rows {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

struct Analysis {
    snapshots: Snapshots,
    use_map_provider: bool,
    scan: Scan,
    query: Query,
    limit: usize,
    depth: Option<usize>,
}
impl Analysis {
    fn group(&mut self, root: Location) -> io::Result<Group> {
        let detailed = self.depth != Some(0);
        let cached = if detailed {
            self.snapshots
                .get(&root)
                .filter(|(report, id)| *id == 0 || report.nodes[*id].complete)
        } else {
            self.snapshots.total(&root).map(|report| (report, 0))
        };
        let reused = cached.is_some();
        let (report, base) = match cached {
            Some(found) => found,
            None => {
                let report = Arc::new(if detailed && !self.use_map_provider {
                    // Search needs native metadata such as modification dates.
                    FolderSize.breakdown(&root, &self.scan)?
                } else {
                    self.snapshots.scan(&root, &self.scan, detailed)?
                });
                if detailed && report.nodes.is_empty() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.snapshots.insert(root.clone(), report.clone());
                (report, 0)
            }
        };
        let (bytes, complete) = if detailed {
            let node = &report.nodes[base];
            (node.bytes, node.complete)
        } else {
            (report.progress.bytes, report.progress.skipped == 0)
        };
        let (files, folders, skipped, issues) = if base == 0 {
            let progress = report.progress;
            let issues=report.issues.iter().map(|issue|json!({"path":root.source.display_path(&issue.path),"error":issue.error.to_string()})).collect::<Vec<_>>();
            (progress.files, progress.folders, progress.skipped, issues)
        } else {
            let (mut files, mut folders) = (0, 0);
            let mut queue = vec![base];
            while let Some(id) = queue.pop() {
                let item = &report.nodes[id];
                match item.kind {
                    Kind::File => files += 1,
                    Kind::Folder => {
                        folders += 1;
                        queue.extend(&item.children);
                    }
                    Kind::Other => {}
                }
            }
            (files, folders, 0, vec![])
        };
        let mut ids = if !detailed {
            vec![]
        } else {
            Index::build(report.clone(), base, &self.scan)?.search(&self.query, &self.scan)?
        };
        if let Some(depth) = self.depth {
            ids.retain(|&id| report.path_below(base, id).components().count() <= depth);
        }
        let matches = ids.len();
        ids.truncate(self.limit);
        let summary = json!({
            "root":root.source.display_path(&root.path),"bytes":bytes,"complete":complete&&skipped==0,
            "files":files,"folders":folders,"skipped":skipped,"issues":issues,"matches":matches,"shown":ids.len(),"reused":reused
        });
        Ok(Group {
            summary,
            rows: Rows {
                source: Some(report),
                base,
                ids,
            },
        })
    }
}

fn cell(text: &str) -> String {
    // Keep an untrusted file name from becoming a spreadsheet formula.
    if text.trim_start().starts_with(['=', '+', '-', '@']) || text.starts_with(['\t', '\n', '\r']) {
        format!("'{text}")
    } else {
        text.to_string()
    }
}

fn csv_report(out: impl Write, groups: &[Group], scan: &Scan) -> io::Result<()> {
    let mut writer = csv::Writer::from_writer(out);
    writer.write_record([
        "root", "path", "kind", "bytes", "modified", "hidden", "system", "complete", "skipped",
        "error",
    ])?;
    for group in groups {
        let root = cell(group.summary["root"].as_str().unwrap_or_default());
        writer.serialize((
            &root,
            "",
            "root",
            group.summary["bytes"].as_u64(),
            "",
            "",
            "",
            group.summary["complete"].as_bool(),
            group.summary["skipped"].as_u64(),
            cell(group.summary["error"].as_str().unwrap_or_default()),
        ))?;
        for row in group.rows.iter() {
            if scan.is_cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            writer.serialize((
                &root,
                cell(&row.path),
                row.kind,
                row.bytes,
                row.modified,
                row.hidden,
                row.system,
                row.complete,
                "",
                "",
            ))?;
        }
    }
    writer.flush()
}

pub fn run(cmd: &str, args: &ArgMatches, scan: Scan) -> io::Result<Value> {
    let query = if cmd == "search" {
        query(args)?
    } else {
        Query::default()
    };
    let mut analysis = Analysis {
        snapshots: Snapshots::default(),
        use_map_provider: cmd == "analyze",
        scan: scan.clone(),
        query,
        limit: args
            .get_one::<usize>("limit")
            .copied()
            .unwrap_or(usize::MAX),
        depth: args.get_one::<usize>("depth").copied(),
    };
    watch::cancellable(
        args.get_one::<String>("cancel-file").map(Path::new),
        || scan.cancel(),
        || {
            let locals = Arc::new(LocalFiles);
            let mut remotes = HashMap::<String, Location>::new();
            let mut roots = vec![];
            for (i, input) in args
                .get_many::<String>("roots")
                .into_iter()
                .flatten()
                .enumerate()
            {
                roots.push((i, address::absolute(input)?));
            }
            roots.sort_by_key(|(_, address)| Path::new(address).components().count());
            let mut groups = Vec::with_capacity(roots.len());
            for (i, address) in roots {
                if scan.is_cancelled() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let location = if !address.contains("://") {
                    Ok(Location {
                        source: locals.clone(),
                        path: address.clone().into(),
                    })
                } else if let Some(location) = remotes.get(&address) {
                    Ok(location.clone())
                } else {
                    address::open(&address, false).inspect(|location| {
                        remotes.insert(address.clone(), location.clone());
                    })
                };
                let group = match location.and_then(|location| analysis.group(location)) {
                    Ok(group) => group,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => return Err(err),
                    Err(err) => Group {
                        summary: json!({"root":address,"complete":false,"error":err.to_string()}),
                        rows: Rows::default(),
                    },
                };
                groups.push((i, group));
            }
            groups.sort_by_key(|(i, _)| *i);
            let groups = groups
                .into_iter()
                .map(|(_, group)| group)
                .collect::<Vec<_>>();
            let complete = groups.iter().all(|group| group.summary["complete"] == true);
            let mut result = json!({"complete":complete,"metric":"logical-bytes","command":cmd});
            if let Some(path) = args.get_one::<String>("export") {
                let path = std::path::absolute(path)?;
                let mut file = tempfile::NamedTempFile::new_in(
                    path.parent()
                        .ok_or_else(|| invalid("invalid export file"))?,
                )?;
                let csv = match value(args, "format") {
                    "csv" => true,
                    "json" => false,
                    _ => path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("csv")),
                };
                if csv {
                    csv_report(&mut file, &groups, &scan)?;
                } else {
                    serde_json::to_writer(
                        &mut file,
                        &Export {
                            command: cmd,
                            metric: "logical-bytes",
                            complete,
                            roots: &groups,
                        },
                    )?;
                }
                if scan.is_cancelled() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                file.flush()?;
                file.as_file().sync_all()?;
                file.persist_noclobber(&path)?;
                result["export"] = json!(path);
                result["roots"] = Value::Array(groups.into_iter().map(|g| g.summary).collect());
            } else {
                result["roots"] = serde_json::to_value(&groups)?;
            }
            Ok(result)
        },
    )
}

#[derive(Serialize)]
struct Export<'a> {
    command: &'a str,
    metric: &'static str,
    complete: bool,
    roots: &'a [Group],
}
