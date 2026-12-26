use super::{Analyzer, AnalyzerCommand, Command, Path, io};

impl AnalyzerCommand for Analyzer {
    fn prepare(program: &Path) -> io::Result<Command> {
        use std::os::windows::process::CommandExt;
        if !program
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut command = itinavis_plugins::client::helper_command(program);
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        Ok(command)
    }
}
