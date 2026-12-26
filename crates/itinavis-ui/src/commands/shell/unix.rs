use super::*;

pub(super) struct Native;

impl LocalShell for Native {
    fn execute(text: &str, cwd: &Path) -> io::Result<String> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", text]);
        capture(command, cwd)
    }

    fn ssh_path(path: String) -> String {
        path
    }
}
