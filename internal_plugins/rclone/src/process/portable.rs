use super::{Command, Path, Rclone, RcloneCommand, io};

impl RcloneCommand for Rclone {
    fn validate(_: &Path) -> io::Result<()> {
        Ok(())
    }

    fn command(path: &Path) -> Command {
        Command::new(path)
    }
}
