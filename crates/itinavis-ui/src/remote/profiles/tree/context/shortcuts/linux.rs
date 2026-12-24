use super::*;
use std::os::unix::fs::PermissionsExt;
pub(super) struct DesktopEntry;

// Exec has its own quoting rules. The desktop entry reader unescapes
// backslashes once before parsing the argument list and field codes.
fn argument(path: &Path) -> io::Result<String> {
    let s = path
        .to_str()
        .filter(|s| !s.contains(char::is_control))
        .ok_or(io::ErrorKind::InvalidInput)?;
    let mut value = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '$' | '\\' | '\x60' => value.push('\\'),
            '%' => value.push('%'),
            _ => {}
        }
        value.push(c);
    }
    value.push('"');
    Ok(value.replace('\\', "\\\\"))
}

impl Shortcut for DesktopEntry {
    const EXTENSION: Option<&'static str> = Some(".desktop");
    fn write(path: &Path, link: &Link) -> io::Result<()> {
        let mut exec = argument(&link.exe)?;
        if let Some(workspace) = &link.workspace {
            exec.push_str(" --workspace ");
            exec.push_str(&argument(workspace)?);
        }
        let name = link
            .name
            .replace('\\', "\\\\")
            .replace(char::is_control, " ");
        std::fs::write(
            path,
            format!(
                "[Desktop Entry]\nType=Application\nName=Itinavis - {name}\nExec={exec} --server {}\nIcon=itinavis\nTerminal=false\n",
                link.id
            ),
        )?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
    }
}
#[test]
fn shortcut_escapes_exec_and_does_not_interpret_the_profile_name() {
    let dir = tempfile::tempdir().unwrap();
    let link = Link {
        exe: "/opt/Itinavis App/ui".into(),
        workspace: Some("/home/test/100% ready".into()),
        id: 7,
        name: "A\nExec=another".into(),
    };
    let path = link.create(dir.path()).unwrap();
    let body = std::fs::read_to_string(path).unwrap();
    assert_eq!(
        body.lines()
            .filter(|l| l.starts_with("Exec="))
            .collect::<Vec<_>>(),
        [r#"Exec="/opt/Itinavis App/ui" --workspace "/home/test/100%% ready" --server 7"#]
    );
}
