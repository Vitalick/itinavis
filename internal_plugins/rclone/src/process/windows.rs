use super::{Command, ErrorKind, Path, Rclone, RcloneCommand, io};
use std::os::windows::process::CommandExt;

impl RcloneCommand for Rclone {
    fn validate(path: &Path) -> io::Result<()> {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    fn command(path: &Path) -> Command {
        let mut command = Command::new(path);
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }
}

#[test]
fn reject_command_scripts_even_with_an_explicit_path() {
    assert_eq!(
        Rclone::validate(Path::new(r"C:\bin\rclone.cmd"))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert!(Rclone::validate(Path::new(r"C:\bin\rclone.EXE")).is_ok());
}
