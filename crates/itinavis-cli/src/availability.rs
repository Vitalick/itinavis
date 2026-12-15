//! Preflight every endpoint before opening even the first one. The JSON
//! script adapter uses the same checks before it executes any of its calls.
use crate::{address, invalid};
use clap::ArgMatches;
use itinavis_plugins::{Plugin, require, supports};
use std::io;

// Only inspect endpoint arguments. For example, search --path is a
// pattern, and a saved job carries its own endpoints in its JSON.
fn action(method: &str) -> Option<(Plugin, &'static [&'static str])> {
    Some(match method {
        "list" | "stat" | "mkdir" | "rename" | "chmod" | "delete" => (Plugin::Files, &["path"]),
        "copy" | "move" => (Plugin::Transfers, &["from", "to"]),
        "compare" | "sync" => (Plugin::Transfers, &["left", "right"]),
        "run" => (Plugin::Transfers, &[]),
        "search" => (Plugin::Search, &["roots"]),
        "analyze" => (Plugin::Analysis, &["roots"]),
        "sftp" => (Plugin::Sftp, &[]),
        // exec is a single non-PTY command, independent of file browsing.
        "key" | "exec" => (Plugin::Ssh, &[]),
        _ => return None,
    })
}

pub(super) fn available(method: &str) -> bool {
    // The local summary route remains usable without the map provider.
    (method == "analyze" && itinavis_plugins::enabled(Plugin::Files))
        || require_action(method).is_ok()
}

pub(super) fn require_action(method: &str) -> io::Result<&'static [&'static str]> {
    if method == "plugins" {
        return Ok(&[]);
    }
    let (plugin, endpoints) = action(method).ok_or_else(|| invalid("unknown command"))?;
    require(plugin)?;
    if !supports(plugin, method) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("plugin {} did not register {method}", plugin.id()),
        ));
    }
    Ok(endpoints)
}

pub(super) fn check(method: &str, args: &ArgMatches) -> io::Result<()> {
    let endpoints = if method == "analyze" && args.get_one::<usize>("depth") == Some(&0) {
        require(Plugin::Files)?;
        &["roots"][..]
    } else {
        require_action(method)?
    };
    for arg in endpoints {
        for endpoint in args.get_many::<String>(arg).into_iter().flatten() {
            address::validate(endpoint)?;
        }
    }
    Ok(())
}
