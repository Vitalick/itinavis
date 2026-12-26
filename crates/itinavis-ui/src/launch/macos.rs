use super::*;
use std::process::Command;

pub(super) struct Native;

impl DesktopLauncher for Native {
    fn open(path: &Path) -> io::Result<()> {
        unix::spawn(Command::new("/usr/bin/open").arg(path))
    }

    fn editor() -> Command {
        let mut command = Command::new("open");
        command.arg("-e");
        command
    }

    fn private_directory() -> io::Result<TempDir> {
        unix::private_directory()
    }

    fn trash(cx: &App) -> impl Future<Output = io::Result<()>> + 'static {
        cx.background_spawn(async {
            let result = Command::new("/usr/bin/osascript")
                .args([
                    "-e",
                    r#"tell application "Finder" to open trash"#,
                    "-e",
                    r#"tell application "Finder" to activate"#,
                ])
                .output()?;
            unix::check_trash(result)
        })
    }
}
