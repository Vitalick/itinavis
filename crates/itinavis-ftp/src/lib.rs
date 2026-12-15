//! FTP facade. Protocol state, TLS and data channels stay in the provider.
#[cfg(test)]
mod tests;
#[path = "../../../sdk/native/ftp_wire.rs"]
mod wire;

use itinavis_files::Location;
use itinavis_fs_sdk::Client;
use itinavis_plugins::Plugin;
use std::io::{self, Read};
use wire::Command;
use zeroize::Zeroizing;

pub fn connect(url: &str, user: &str, password: &str, read_only: bool) -> io::Result<Location> {
    connect_with_account(url, user, password, "", read_only)
}

pub fn connect_with_account(
    url: &str,
    user: &str,
    password: &str,
    account: &str,
    read_only: bool,
) -> io::Result<Location> {
    Client::new(Plugin::Ftp)?
        .create(
            None,
            Command::Connect {
                url: url.into(),
                user: user.into(),
                password: Zeroizing::new(password.into()),
                account: Zeroizing::new(account.into()),
                read_only,
            },
        )?
        .into_location()
}

/// Read a file URL from a byte offset. A nonzero offset requires SIZE and REST.
/// Drain the stream to verify the length and final status. Callers must verify
/// their existing prefix independently as FTP provides no snapshot guarantee.
pub fn open_at(
    file_url: &str,
    user: &str,
    password: &str,
    account: &str,
    offset: u64,
) -> io::Result<Box<dyn Read + Send>> {
    Ok(Client::new(Plugin::Ftp)?
        .create(
            None,
            Command::Open {
                url: file_url.into(),
                user: user.into(),
                password: Zeroizing::new(password.into()),
                account: Zeroizing::new(account.into()),
                offset,
            },
        )?
        .into_reader())
}
