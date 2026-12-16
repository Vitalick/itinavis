//! HTTP and WebDAV share a single provider for their transport.
#[cfg(test)]
mod tests;
#[path = "../../../sdk/native/webdav_wire.rs"]
mod wire;

use itinavis_files::Location;
use itinavis_fs_sdk::Client;
use itinavis_plugins::Plugin;
use std::io;
use wire::Command;
use zeroize::Zeroizing;

fn provider() -> io::Result<Client> {
    itinavis_network_tls::install();
    Client::new(Plugin::WebDav)
}

pub fn connect(url: &str, user: &str, password: &str, read_only: bool) -> io::Result<Location> {
    open(url, user, password, read_only, false)
}

pub fn resource(url: &str, user: &str, password: &str) -> io::Result<Location> {
    itinavis_plugins::require(Plugin::Http)?;
    open(url, user, password, true, true)
}

fn open(
    url: &str,
    user: &str,
    password: &str,
    read_only: bool,
    resource: bool,
) -> io::Result<Location> {
    provider()?
        .create(
            None,
            Command::Connect {
                url: url.into(),
                user: user.into(),
                password: Zeroizing::new(password.into()),
                read_only,
                resource,
            },
        )?
        .into_location()
}

pub fn methods(url: &str, user: &str, password: &str) -> io::Result<Vec<String>> {
    provider()?.request(
        None,
        Command::Methods {
            url: url.into(),
            user: user.into(),
            password: Zeroizing::new(password.into()),
        },
    )
}
