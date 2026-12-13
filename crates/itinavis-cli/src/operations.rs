use super::{address, approved, invalid, value};
use clap::ArgMatches;
use itinavis_files::{
    CopyProgress, Entry, Kind, Location, Publication,
    transfer::{Action, Manifest},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io;

pub(super) fn details(root: &Location, e: &Entry) -> Value {
    let meta = e.metadata;
    json!({"path":root.source.display_path(&e.path),"kind":match e.kind {Kind::File=>"file",Kind::Folder=>"folder",Kind::Other=>"other"},
        "bytes":e.size,"modified":meta.modified.map(jiff::Timestamp::try_from).and_then(Result::ok).map(|t|t.to_string()),
        "permissions":meta.permissions.map(|value|format!("{value:o}")),"attributes":meta.attributes,"hidden":e.hidden,"system":e.system})
}

pub(super) fn run(
    cmd: &str,
    args: &ArgMatches,
    p: &CopyProgress,
    max_rows: usize,
) -> io::Result<Value> {
    run_with(cmd, args, p, max_rows, address::open)
}

/// An interactive session supplies already connected endpoints. All checks,
/// previews and approval tokens follow the same path as one-shot commands.
pub(super) fn run_with(
    cmd: &str,
    args: &ArgMatches,
    p: &CopyProgress,
    max_rows: usize,
    open: impl Fn(&str, bool) -> io::Result<Location>,
) -> io::Result<Value> {
    let mut requests = vec![];
    let destination = if matches!(cmd, "copy" | "move") {
        let path = value(args, "to");
        let target = open(path, false)?;
        writable(&target)?;
        if target.source.is_link(&target.path)?
            || target
                .source
                .transfer_info(&target.path)?
                .is_none_or(|e| e.kind != Kind::Folder)
        {
            return Err(invalid("expected a destination folder"));
        }
        for item in args.get_many::<String>("from").into_iter().flatten() {
            requests.push(open(item, true)?);
        }
        Some(target)
    } else {
        let item = open(value(args, "path"), cmd != "list")?;
        if cmd == "list" {
            let entries = item.source.list_checked(&item.path, &|| p.checkpoint())?;
            if entries.len() > max_rows {
                return Err(invalid("too many entries for a single response"));
            }
            return Ok(Value::Array(
                entries.iter().map(|e| details(&item, e)).collect(),
            ));
        }
        if cmd == "stat" {
            return item
                .source
                .transfer_info(&item.path)?
                .map(|e| details(&item, &e))
                .ok_or_else(|| io::ErrorKind::NotFound.into());
        }
        if matches!(cmd, "mkdir" | "rename" | "chmod") {
            return single(cmd, args, item, p);
        }
        requests.push(item);
        None
    };
    let mut plans = vec![];
    let mut rows = vec![];
    let mut targets = std::collections::BTreeSet::new();
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let action = match cmd {
        "copy" => Action::Copy,
        "move" => Action::Move,
        "delete" => Action::Delete,
        _ => return Err(invalid("unknown command")),
    };
    hash.update(cmd);
    if let Some(dest) = &destination {
        serde_json::to_writer(
            &mut hash,
            &(
                dest.source.transfer_endpoint(),
                dest.storage_path(),
                dest.source.transfer_id(&dest.path)?,
            ),
        )?;
    }
    for source in requests {
        if action != Action::Copy {
            writable(&source)?;
        }
        let path = &source.path;
        let parent = path
            .parent()
            .ok_or_else(|| invalid("refusing a storage root"))?;
        if source.source.is_link(parent)? || source.source.is_link(path)? {
            return Err(invalid("symbolic links are not supported"));
        }
        let item = source
            .source
            .transfer_info(path)?
            .ok_or(io::ErrorKind::NotFound)?;
        if let Some(dest) = &destination {
            let target = dest
                .source
                .child(&dest.path, &source.source.transfer_name(path)?)?;
            if !targets.insert(target.clone()) || dest.source.transfer_info(&target)?.is_some() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            if item.kind == Kind::Folder
                && dest.same_storage(&source)
                && dest.storage_path().starts_with(source.storage_path())
            {
                return Err(invalid("destination is inside source"));
            }
        }
        let plan = Manifest::scan(source.at(parent.to_owned()), vec![item], p)?;
        serde_json::to_writer(
            &mut hash,
            &(source.source.transfer_endpoint(), source.storage_path()),
        )?;
        for entry in plan.entries() {
            p.checkpoint()?;
            if rows.len() == max_rows {
                return Err(invalid("too many entries for a single response"));
            }
            let row = details(&source, entry);
            total = total.saturating_add(entry.size.unwrap_or_default());
            serde_json::to_writer(&mut hash, &(&row, source.source.transfer_id(&entry.path)?))?;
            rows.push(row);
        }
        plans.push(plan);
    }
    let count = rows.len();
    let token = format!("{:x}", hash.finalize());
    let apply = approved(args, &token, cmd != "copy")?;
    if !apply {
        return Ok(
            json!({"applied":false,"command":cmd,"token":token,"to":destination.map(|d|d.source.display_path(&d.path)),"entries":rows,"bytes":total}),
        );
    }
    let options = itinavis_cli::transfer_options(destination.as_ref());
    p.prepare_batch(total, count);
    for plan in plans {
        if let Err(e) = plan.execute(action, destination.as_ref(), &options, p) {
            let (f, d) = p.completed();
            if f + d != 0 {
                return Err(io::Error::new(
                    e.kind(),
                    format!("completed {} of {count} · {e}", f + d),
                ));
            }
            return Err(e);
        }
    }
    let (f, d) = p.completed();
    if f + d != count as u64 {
        return Err(io::Error::other(format!("completed {} of {count}", f + d)));
    }
    Ok(json!({"applied":true,"command":cmd,"completed":count,"bytes":total}))
}

fn writable(target: &Location) -> io::Result<()> {
    if target.source.publication() == Publication::ReadOnly {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "read-only destination",
        ));
    }
    Ok(())
}

fn single(cmd: &str, args: &ArgMatches, item: Location, p: &CopyProgress) -> io::Result<Value> {
    writable(&item)?;
    let parent = item
        .path
        .parent()
        .ok_or_else(|| invalid("refusing a storage root"))?;
    if item.source.is_link(parent)? {
        return Err(invalid("symbolic link parent"));
    }
    if cmd == "mkdir" {
        if item.source.transfer_info(&item.path)?.is_some() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let apply = args.get_flag("apply");
        if args.contains_id("approve") {
            return Err(invalid("use --apply for creation"));
        }
        if apply {
            p.checkpoint()?;
            item.source.create_dir(&item.path)?;
        }
        return Ok(
            json!({"applied":apply,"command":cmd,"path":item.source.display_path(&item.path)}),
        );
    }
    let entry = item
        .source
        .transfer_info(&item.path)?
        .ok_or(io::ErrorKind::NotFound)?;
    if item.source.is_link(&item.path)? || entry.kind == Kind::Other {
        return Err(invalid("unsupported entry"));
    }
    let mut result = json!({"command":cmd,"item":details(&item,&entry)});
    let apply = if cmd == "rename" {
        let name = value(args, "name");
        let target = item.source.child(parent, name.as_ref())?;
        result["to"] = item.source.display_path(&target).into();
        if args.contains_id("approve") {
            return Err(invalid("use --apply for rename"));
        }
        let apply = args.get_flag("apply");
        if apply {
            p.checkpoint()?;
            item.rename(name.as_ref())?;
        }
        apply
    } else {
        let mode = u32::from_str_radix(value(args, "permissions"), 8)
            .ok()
            .filter(|n| *n <= 0o777)
            .ok_or_else(|| invalid("expected an octal mode between 000 and 777"))?;
        if entry.metadata.permissions.is_none() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        result["permissions"] = format!("{mode:o}").into();
        let id = item.source.transfer_id(&item.path)?;
        let token = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                &result,
                id,
                item.source.transfer_endpoint()
            ))?)
        );
        let apply = approved(args, &token, true)?;
        result["token"] = token.into();
        if apply {
            if item.source.transfer_id(&item.path)? != id || item.source.is_link(&item.path)? {
                return Err(invalid("item changed"));
            }
            let mut meta = entry.metadata;
            meta.permissions = Some(mode);
            p.checkpoint()?;
            item.source.set_file_info(&item.path, &meta, false, true)?;
        }
        apply
    };
    result["applied"] = apply.into();
    Ok(result)
}
