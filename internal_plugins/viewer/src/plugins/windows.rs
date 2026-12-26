use super::{ViewerHost, ViewerPlugin, extension, is_wlx};
use std::{
    io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

mod wlx;
const HOST_MODE: &str = "--itinavis-wlx";

pub(super) struct Host;

impl ViewerHost for Host {
    fn accepts(program: &Path, preview: bool) -> bool {
        extension(program).is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            || (!preview && is_wlx(program))
    }

    fn check_external(program: &Path) -> io::Result<()> {
        if is_wlx(program) {
            wlx::check_architecture(program)?;
        }
        Ok(())
    }

    fn external_command(program: &Path) -> io::Result<Command> {
        if !is_wlx(program) {
            return Ok(itinavis_plugins::helper_command(program));
        }
        let mut command = itinavis_plugins::helper_command(&std::env::current_exe()?);
        itinavis_plugins::compat::worker_environment(&mut command);
        command.arg(HOST_MODE);
        if let Some(addon) = itinavis_plugins::registry()
            .addons()
            .iter()
            .find(|a| a.adapter.as_deref() == Some("wlx") && a.program == program)
        {
            command.arg(&addon.id);
        }

        Ok(command)
    }

    fn configure_preview(command: &mut Command) {
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    fn run_host() {
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() != Some(std::ffi::OsStr::new(HOST_MODE)) {
            return;
        }
        let result = (|| -> io::Result<()> {
            itinavis_plugins::compat::init_worker()?;
            let first = args.next().ok_or(io::ErrorKind::InvalidInput)?;
            let (id, path) = match args.next() {
                Some(path) => (
                    Some(
                        first
                            .into_string()
                            .map_err(|_| io::ErrorKind::InvalidInput)?,
                    ),
                    PathBuf::from(path),
                ),
                None => (None, PathBuf::from(first)),
            };
            if !path.is_absolute() || args.next().is_some() || !path.is_file() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let plugin = if let Some(id) = id {
                itinavis_plugins::registry()
                    .addons()
                    .iter()
                    .find(|a| a.id == id && a.adapter.as_deref() == Some("wlx"))
                    .and_then(|a| ViewerPlugin::from_addon(a, &path))
            } else {
                ViewerPlugin::for_file(&path)?
            }
            .filter(|plugin| is_wlx(&plugin.program))
            .ok_or(io::ErrorKind::Unsupported)?;
            wlx::show(&plugin.program, &path)
        })();
        let code = result.err().map(wlx::exit_code).unwrap_or_default();
        std::process::exit(code);
    }
}
