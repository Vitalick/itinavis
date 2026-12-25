use super::*;

pub(super) struct Unix;

impl ShellPrograms for Unix {
    const PREVIEW_IN_MENU: bool = false;

    fn discover(programs: &mut Programs) {
        if let Some(shell) = std::env::var_os("SHELL") {
            programs.add("SHELL", shell.into());
        }
        programs.add_from_path(&["bash", "zsh", "fish", "sh", "pwsh"]);
        programs.add("sh", PathBuf::from("/bin/sh"));
    }

    fn title(key: &str, path: Option<&Path>) -> String {
        if key == "SHELL" {
            let shell = path
                .map(Path::to_owned)
                .or_else(|| std::env::var_os("SHELL").map(PathBuf::from));
            if let Some(name) = shell.as_deref().and_then(Path::file_name) {
                return name.to_string_lossy().into_owned();
            }
        }
        key.to_owned()
    }
}
