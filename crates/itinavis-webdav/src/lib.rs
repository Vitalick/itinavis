//! HTTP resources and WebDAV collections exposed through FileSource.
use itinavis_files::Location;
use std::io;

pub fn connect(url: &str, user: &str, password: &str, read_only: bool) -> io::Result<Location> {
    mount::open(url, user, password, read_only, false)
}

pub fn resource(url: &str, user: &str, password: &str) -> io::Result<Location> {
    mount::open(url, user, password, true, true)
}

mod mount;
pub use mount::methods;
#[cfg(test)]
mod tests;
mod wire;
mod xml;
