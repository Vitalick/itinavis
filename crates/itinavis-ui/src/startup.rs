use crate::{Settings, Workspace, settings::config_file, view::WorkMode};
use itinavis_files_ui::FileDesign;
use serde::{Deserialize, Serialize};
use std::{ffi::OsString, io, path::PathBuf, sync::OnceLock};

mod home;
pub(crate) use home::StartPage;

#[cfg(test)]
mod tests;

pub(crate) fn folder_prompt() -> gpui_kit::PathPromptOptions {
    gpui_kit::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(itinavis::label("startup.choose_folder").into()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FolderMode {
    #[default]
    Current,
    Single,
    Pair,
    Home,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Folders {
    pub mode: FolderMode,
    pub paths: [PathBuf; 2],
}

impl Folders {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Existing profiles and workspaces predate the platform-specific defaults.
/// Only bootstrap a new profile after resolving --portable or --workspace.
pub(crate) fn initialize_profile() -> io::Result<()> {
    for name in [
        "appearance",
        "appearance.bak",
        "workspace.json",
        "workspace.json.bak",
    ] {
        if config_file(name)?.try_exists()? {
            return Ok(());
        }
    }
    let mut initial = Settings::default();
    initial.options.design = if cfg!(target_os = "macos") {
        FileDesign::Finder
    } else if cfg!(windows) {
        FileDesign::Explorer
    } else {
        FileDesign::Places
    };
    initial.configured = true;
    initial.save()
}

impl Settings {
    /// None means restore the last session. Keep the existing switch so older
    /// profiles, saved servers and the layout writer all agree on this policy.
    pub(crate) fn opening(&self) -> Option<FolderMode> {
        (!self.restore_layout).then_some(self.startup_folders.mode)
    }

    pub(crate) fn select_opening(&mut self, choice: Option<FolderMode>) {
        self.restore_layout = choice.is_none();
        self.startup_folders.mode = choice.unwrap_or_default();
        self.startup.dual = choice == Some(FolderMode::Pair);
        self.startup.mode = WorkMode::Files;
        self.ask_at_start = false;
        self.startup_profile = None;
    }
}

impl Workspace {
    /// Restore takes precedence over presets. A path passed on the command
    /// line replaces only the active folder, including in a two-pane preset.
    pub(crate) fn open_startup_folders(
        &mut self,
        explicit: bool,
        win: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        if matches!(self.mode, WorkMode::Ssh | WorkMode::Both)
            || explicit
            || self.settings.ask_at_start
        {
            self.mode = WorkMode::Files;
            self.solo = false;
        }
        if self.restore_layout(explicit, win, cx) {
            self.restored = true;
            return;
        }
        let mode = self.settings.opening().unwrap_or_default();
        if mode == FolderMode::Home && !explicit {
            self.reset_empty_window(win, cx);
            self.show_start_page(cx);
            return;
        }
        let location = |index: usize| {
            let path = &self.settings.startup_folders.paths[index];
            if path.is_absolute()
                && (index != 0 || !explicit)
                && matches!(mode, FolderMode::Single | FolderMode::Pair)
            {
                self.local.at(path.clone())
            } else {
                self.local.clone()
            }
        };
        let dual = self.mode == WorkMode::Files
            && (mode == FolderMode::Pair
                || mode == FolderMode::Current && self.settings.startup.dual);
        let right = dual.then(|| location(1));
        self.add_files(0, location(0), win, cx);
        if let Some(right) = right {
            let second = self.split_leaf(0, itinavis::Axis::Columns);
            self.add_files(second, right, win, cx);
        }
    }
}

static EXPLICIT: OnceLock<bool> = OnceLock::new();
static SERVER: OnceLock<u64> = OnceLock::new();

pub(super) fn server() -> Option<u64> {
    SERVER.get().copied()
}

pub fn explicit_folder() -> bool {
    EXPLICIT.get().copied().unwrap_or(false)
}

#[derive(Default)]
struct Launch {
    server: Option<u64>,
    workspace: Option<PathBuf>,
    folder: Option<PathBuf>,
    expected_update: Option<semver::Version>,
}

fn parse(mut args: impl Iterator<Item = OsString>) -> io::Result<Launch> {
    let mut launch = Launch::default();
    let mut options = true;
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    while let Some(arg) = args.next() {
        if options && arg == "--" {
            options = false;
        } else if options && arg == "--server" {
            if launch.server.is_some() || launch.folder.is_some() {
                return Err(invalid());
            }
            let value = args.next().ok_or_else(invalid)?;
            launch.server = Some(
                value
                    .to_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|id| *id != 0)
                    .ok_or_else(invalid)?,
            );
        } else if options && arg == crate::updates::UPDATED {
            if launch.expected_update.is_some() {
                return Err(invalid());
            }
            let version = args.next().ok_or_else(invalid)?;
            launch.expected_update = Some(
                version
                    .to_str()
                    .ok_or_else(invalid)?
                    .parse()
                    .map_err(|_| invalid())?,
            );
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
            || launch.server.is_some()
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

pub fn configure() -> io::Result<(PathBuf, Option<semver::Version>)> {
    let launch = parse(std::env::args_os().skip(1))?;
    itinavis_config::configure_workspace(launch.workspace)?;
    if let Some(id) = launch.server {
        let _ = SERVER.set(id);
    }
    let _ = EXPLICIT.set(launch.folder.is_some());
    Ok((
        launch.folder.map_or_else(std::env::current_dir, Ok)?,
        launch.expected_update,
    ))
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
    let launch = args(&["--workspace", "team data", crate::updates::UPDATED, "0.5.1"]).unwrap();
    assert!(launch.workspace.unwrap().ends_with("team data"));
    assert_eq!(launch.expected_update, Some(semver::Version::new(0, 5, 1)));
    assert!(launch.folder.is_none());
    assert_eq!(
        args(&["--workspace", "team data", "--server", "42"])
            .unwrap()
            .server,
        Some(42)
    );
    for values in [
        &["--server", "0"][..],
        &["--server", "1", "--server", "2"],
        &["--server", "1", "folder"],
        &["--server"],
        &[crate::updates::UPDATED, "invalid"][..],
        &[crate::updates::UPDATED],
        &["--workspace"][..],
        &["--workspace", "--portable"],
        &["--portable", "--workspace", "a"],
        &["first", "second"],
        &["--other"],
    ] {
        assert!(args(values).is_err());
    }
}
