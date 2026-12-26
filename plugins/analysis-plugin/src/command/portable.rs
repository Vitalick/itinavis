use super::{Analyzer, AnalyzerCommand, Command, Path, io};

impl AnalyzerCommand for Analyzer {
    fn prepare(program: &Path) -> io::Result<Command> {
        Ok(itinavis_plugins::client::helper_command(program))
    }
}
