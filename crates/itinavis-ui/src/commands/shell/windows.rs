use super::*;

pub(super) struct Native;

impl LocalShell for Native {
    fn execute(text: &str, cwd: &Path) -> io::Result<String> {
        // cmd /c stops at the first newline. Run one UTF-8 batch for a block
        // so directory and environment changes carry over to subsequent lines.
        let script = if text.contains(['\r', '\n']) {
            use std::io::Write as _;
            let mut file = tempfile::Builder::new().suffix(".cmd").tempfile()?;
            file.write_all(b"@echo off\r\nchcp 65001 >nul\r\n")?;
            for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
                write!(file, "{line}\r\n")?;
            }
            Some(file.into_temp_path())
        } else {
            None
        };
        let command = {
            use std::os::windows::process::CommandExt;
            let mut c = Command::new("cmd.exe");
            c.creation_flags(0x08000000).args(["/d", "/s", "/c"]);
            if let Some(script) = &script {
                c.raw_arg(format!("\"\"{}\"\"", script.display()));
            } else {
                c.raw_arg(format!("\"{text}\""));
            }
            c
        };
        // Keep the temporary script alive until cmd.exe exits.
        capture(command, cwd)
    }

    fn ssh_path(path: String) -> String {
        // Joining a child on Windows inserts backslashes into SFTP paths.
        path.replace('\\', "/")
    }
}
