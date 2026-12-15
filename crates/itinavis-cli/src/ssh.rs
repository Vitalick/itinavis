mod shell;
use super::{address, invalid, value};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use clap::ArgMatches;
use serde_json::{Value, json};
use std::{io, path::Path, time::Duration};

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
            address::validate_ssh(target)?;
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
        "sftp" => shell::run(path(), args.get_flag("apply")),
        _ => Err(invalid("unknown SSH command")),
    }
}
