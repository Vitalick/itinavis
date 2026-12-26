//! Platform policy for executable add-ons and legacy compatibility workers.
use super::{Addon, Entry};
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(not(windows))]
mod portable;
#[cfg(windows)]
mod windows;
#[cfg(not(windows))]
pub(super) use portable::Host;
#[cfg(windows)]
pub(super) use windows::Host;

pub(super) trait PluginHost {
    const SUPPORTS_COMPAT: bool;
    fn resolve_program(path: &Path, program: &mut PathBuf) -> Result<(), &'static str>;
    fn command(addon: &Addon) -> io::Result<Command> {
        Ok(addon_command(addon))
    }
    fn discover(_: &Path, _: &BTreeSet<String>, _: &mut Vec<Entry>, _: &mut Vec<Addon>) {}
    fn is_legacy_viewer(_: &Path) -> bool {
        false
    }
    fn check_architecture(_: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn run_worker(_: &str) -> io::Result<u8> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn resolve_regular(path: &Path, program: &mut PathBuf) -> Result<(), &'static str> {
    *program = path.join(&*program);
    if !super::addon::regular(program) {
        return Err("missing");
    }
    Ok(())
}

fn addon_command(addon: &Addon) -> Command {
    let mut command = super::helper_command(&addon.program);
    command.arg("itinavis-plugin-v1");
    command
}

/// Whether this host supports legacy plugin workers.
pub fn supported() -> bool {
    Host::SUPPORTS_COMPAT
}

pub fn check_architecture(path: &Path) -> io::Result<()> {
    Host::check_architecture(path)
}

pub fn worker_environment(command: &mut std::process::Command) {
    if let Some(path) = itinavis_config::workspace() {
        command.env("ITINAVIS_WORKER_PROFILE", path);
    }
    if let Some(disabled) = std::env::var_os("ITINAVIS_DISABLE_PLUGINS") {
        command.env("ITINAVIS_DISABLE_PLUGINS", disabled);
    }
}

pub fn init_worker() -> io::Result<()> {
    if let Some(path) = std::env::var_os("ITINAVIS_WORKER_PROFILE") {
        itinavis_config::set_workspace(path.into())?;
    }
    Ok(())
}

/// Resolve the ID from the trusted installation again, never from a path
/// supplied by the file being viewed or a command line.
pub fn run_worker(id: &str) -> io::Result<u8> {
    Host::run_worker(id)
}

#[test]
fn executable_addons_require_an_installed_regular_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut name = PathBuf::from("plugin");
    assert_eq!(Host::resolve_program(dir.path(), &mut name), Err("missing"));
    assert_eq!(
        name,
        dir.path()
            .join(format!("plugin{}", std::env::consts::EXE_SUFFIX))
    );
    std::fs::create_dir(&name).unwrap();
    assert_eq!(
        Host::resolve_program(dir.path(), &mut PathBuf::from("plugin")),
        Err("missing")
    );
    if !supported() {
        assert_eq!(
            run_worker("missing").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }
}
