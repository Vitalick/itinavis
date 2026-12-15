//! S3 client, credentials, signing and object-store mount.
mod keys;
mod s3;

use itinavis_files::Location;
use itinavis_s3::{BucketBrowser, Client, Config, Credentials};
use std::io;
use std::sync::Arc;
#[path = "../../../plugins/modules/s3.rs"]
mod policy;
pub use policy::sdk;
#[path = "../../../sdk/native/s3_wire.rs"]
mod wire_abi;
use itinavis_fs_sdk::Reply;
use wire_abi::Command;

itinavis_plugins::export_host_bridge!();
itinavis_fs_sdk::export_filesystem!(request);

fn request(id: u64, input: &[u8]) -> io::Result<Reply> {
    let command: Command =
        serde_json::from_slice(input).map_err(|_| io::ErrorKind::InvalidInput)?;
    let credentials = || -> io::Result<Credentials> {
        if id == 0 {
            Ok(Credentials::anonymous())
        } else {
            Ok((*itinavis_fs_sdk::get::<Credentials>(id)?).clone())
        }
    };
    match command {
        Command::New {
            access,
            secret,
            token,
        } => Reply::object(Credentials::new(
            &access,
            &secret,
            token.as_ref().map(|t| t.as_str()),
        )?),
        Command::Environment => Reply::object(Credentials::from_env()?),
        Command::Profile(name) => Reply::object(Credentials::profile(&name)?),
        Command::ProfileNames => Reply::json(Credentials::profile_names()?),
        Command::Browse(config) => Reply::object(BucketBrowser::new(config, credentials()?)?),
        Command::List(cursor) => {
            Reply::json(itinavis_fs_sdk::get::<BucketBrowser>(id)?.list(cursor.as_deref())?)
        }
        Command::Connect(config, mut prefix) => {
            if !prefix.is_empty() && !prefix.ends_with('/') {
                prefix.push('/');
            }
            if prefix.len() > 1024 || prefix.contains('\0') {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let namespace = format!(
                "s3:{}:{}",
                config.endpoint.trim_end_matches('/').to_ascii_lowercase(),
                config.bucket
            );
            let bucket = config.bucket.clone();
            let client = Client::new(config, credentials()?)?;
            let source = s3::Mount {
                read_only: client.is_read_only(),
                client,
                bucket,
                namespace,
                prefix,
            };
            Reply::object(Location {
                source: Arc::new(source),
                path: "/".into(),
            })
        }
    }
}
