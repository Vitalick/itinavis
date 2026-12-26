use super::*;
use std::process::Command;

pub(super) struct Native;

impl DesktopLauncher for Native {
    fn open(path: &Path) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let executable = std::fs::metadata(path)?.permissions().mode() & 0o111 != 0;
        if archive::app_image(path) && !executable {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        let mut command = if executable && !archive::supported(path) {
            let mut command = Command::new(path);
            if let Some(parent) = path.parent() {
                command.current_dir(parent);
            }
            command
        } else {
            let mut command = Command::new("xdg-open");
            command.arg(path);
            command
        };
        unix::spawn(&mut command)
    }

    fn editor() -> Command {
        Command::new("xdg-open")
    }

    fn private_directory() -> io::Result<TempDir> {
        unix::private_directory()
    }

    fn trash(cx: &App) -> impl Future<Output = io::Result<()>> + 'static {
        cx.background_spawn(async {
            unix::check_trash(Command::new("xdg-open").arg("trash:///").output()?)
        })
    }
}
