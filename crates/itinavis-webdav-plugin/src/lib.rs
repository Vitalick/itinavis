//! HTTP resources and WebDAV collections exposed through FileSource.
use std::io;

mod mount;
pub use mount::methods;
mod wire;
mod xml;

#[path = "../../../plugins/modules/webdav.rs"]
mod policy;
pub use policy::sdk;
#[path = "../../../sdk/native/webdav_wire.rs"]
mod wire_abi;
use itinavis_fs_sdk::Reply;
use wire_abi::Command;

itinavis_plugins::export_host_bridge!();
itinavis_fs_sdk::export_filesystem!(request);

fn request(_: u64, input: &[u8]) -> io::Result<Reply> {
    let command: Command =
        serde_json::from_slice(input).map_err(|_| io::ErrorKind::InvalidInput)?;
    match command {
        Command::Connect {
            url,
            user,
            password,
            read_only,
            resource,
        } => Reply::object(mount::open(
            &url,
            &user,
            &password,
            read_only || resource,
            resource,
        )?),
        Command::Methods {
            url,
            user,
            password,
        } => Reply::json(methods(&url, &user, &password)?),
    }
}
