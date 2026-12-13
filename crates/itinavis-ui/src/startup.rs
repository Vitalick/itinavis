use std::{ffi::OsString, io, path::PathBuf, sync::OnceLock};

static EXPLICIT: OnceLock<bool> = OnceLock::new();

pub fn explicit_folder() -> bool {
    EXPLICIT.get().copied().unwrap_or(false)
}

#[derive(Default)]
struct Launch {
    workspace: Option<PathBuf>,
    folder: Option<PathBuf>,
}

fn parse(mut args: impl Iterator<Item = OsString>) -> io::Result<Launch> {
    let mut launch = Launch::default();
    let mut options = true;
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    while let Some(arg) = args.next() {
        if options && arg == "--" {
            options = false;
        } else if options && (arg == "--portable" || arg == "--workspace") {
            if launch.workspace.is_some() {
                return Err(invalid());
            }
            launch.workspace = Some(if arg == "--portable" {
                itinavis_config::portable_dir()?
            } else {
                let root = args
                    .next()
                    .filter(|v| !v.is_empty() && !v.to_string_lossy().starts_with("--"))
                    .ok_or_else(invalid)?;
                std::path::absolute(root)?
            });
        } else if launch.folder.is_some()
            || arg.is_empty()
            || (options && arg.to_string_lossy().starts_with("--"))
        {
            return Err(invalid());
        } else {
            launch.folder = Some(std::path::absolute(arg)?);
        }
    }
    Ok(launch)
}

pub fn configure() -> io::Result<PathBuf> {
    let launch = parse(std::env::args_os().skip(1))?;
    if let Some(root) = launch.workspace {
        itinavis_config::set_workspace(root)?;
    }
    let _ = EXPLICIT.set(launch.folder.is_some());
    launch.folder.map_or_else(std::env::current_dir, Ok)
}

#[test]
fn startup_flags_do_not_override_the_selected_tab_on_restore() {
    let args = |values: &[&str]| parse(values.iter().map(OsString::from));
    let launch = args(&["--portable"]).unwrap();
    assert_eq!(
        launch.workspace,
        Some(itinavis_config::portable_dir().unwrap())
    );
    assert!(launch.folder.is_none());
    let launch = args(&["--workspace", "team data", "--", "--folder"]).unwrap();
    assert!(launch.workspace.unwrap().ends_with("team data"));
    assert!(launch.folder.unwrap().ends_with("--folder"));
    for values in [
        &["--workspace"][..],
        &["--workspace", "--portable"],
        &["--portable", "--workspace", "a"],
        &["first", "second"],
        &["--other"],
    ] {
        assert!(args(values).is_err());
    }
}
