use super::*;

pub(super) struct Windows;

impl ShellPrograms for Windows {
    const PREVIEW_IN_MENU: bool = true;

    fn discover(programs: &mut Programs) {
        let windows = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let system = windows.join("System32");
        if let Some(program_files) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
            programs.add("PowerShell 7", program_files.join(r"PowerShell\7\pwsh.exe"));
            programs.add("Git Bash", program_files.join(r"Git\bin\bash.exe"));
        }
        programs.add(
            "Windows PowerShell",
            system.join(r"WindowsPowerShell\v1.0\powershell.exe"),
        );
        programs.add(
            "CMD",
            std::env::var_os("COMSPEC")
                .map(PathBuf::from)
                .unwrap_or_else(|| system.join("cmd.exe")),
        );
        programs.add("WSL", system.join("wsl.exe"));
        programs.add("MSYS2", PathBuf::from(r"C:\msys64\usr\bin\bash.exe"));
        programs.add_from_path(&["pwsh.exe"]);
    }

    fn title(key: &str, _: Option<&Path>) -> String {
        match key {
            "pwsh.exe" => "PowerShell 7".to_owned(),
            _ => key.to_owned(),
        }
    }
}
