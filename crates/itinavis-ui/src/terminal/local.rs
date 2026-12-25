use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::{
    IndexPath,
    input::TextareaState,
    menu::PopupMenu,
    select::{SelectEvent, SelectItem, SelectState},
};
use itinavis_local::{Command, Terminal};
use itinavis_ui_components::Textarea;
use std::{cell::OnceCell, io, rc::Rc};

mod integration;
pub(super) use integration::{is_powershell, powershell_path, wsl_path};
mod shells;
use shells::programs;

#[derive(Clone)]
pub(super) struct Launch {
    pub(super) cwd: PathBuf,
    pub(super) command: Command,
    emulation: Emulation,
    program: String,
    /// Stable manifest ID. An add-on title must never be treated as a system shell.
    addon: Option<String>,
    integration: bool,
    linked_files: Option<EntityId>,
    axis: SplitAxis,
    restore: bool,
}

impl Launch {
    fn title(&self) -> String {
        if self.addon.is_some() {
            return self.program.clone();
        }
        shells::title(&self.program, Some(self.command.program()))
    }

    pub(super) fn change_dir(&self, path: &Path) -> Option<Vec<u8>> {
        let path = path.to_str()?;
        if !Path::new(path).is_absolute() || path.contains(char::is_control) {
            return None;
        }
        let program = self
            .command
            .program()
            .file_stem()?
            .to_str()?
            .to_ascii_lowercase();
        match program.as_str() {
            "powershell" | "pwsh" => {
                // PowerShell also treats typographical apostrophes as delimiters.
                // Preserve the actual file name after escaping them.
                let mut literal = String::new();
                for ch in path.chars() {
                    if matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
                        literal.push('\'');
                    }
                    literal.push(ch);
                }
                Some(format!("Set-Location -LiteralPath '{literal}'\r").into_bytes())
            }
            "cmd"
                if !path.contains(['%', '!', '"', '^', '&', '|', '<', '>', '(', ')'])
                    && !path.starts_with("\\\\") =>
            {
                Some(format!("cd /d \"{path}\"\r").into_bytes())
            }
            "bash" | "sh" | "zsh" if cfg!(unix) => change_dir(Path::new(path)),
            _ => None,
        }
    }
}

/// Never turn terminal output into a request to an arbitrary network share.
pub(super) fn reported_path(path: &str) -> Option<PathBuf> {
    if path.chars().any(char::is_control)
        || path.split(['/', '\\']).any(|s| matches!(s, "." | ".."))
    {
        return None;
    }
    #[cfg(windows)]
    {
        let path = path.strip_prefix('/').unwrap_or(path);
        if !matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
        {
            return None;
        }
        Some(PathBuf::from(path.replace('/', "\\")))
    }
    #[cfg(not(windows))]
    absolute(path)
}

pub(crate) fn network_path(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        !matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    {
        path.as_os_str().as_encoded_bytes().starts_with(b"//")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Position {
    #[default]
    Below,
    Right,
    Tab,
}

impl Position {
    fn split(self) -> Option<SplitAxis> {
        match self {
            Self::Below => Some(SplitAxis::Rows),
            Self::Right => Some(SplitAxis::Columns),
            Self::Tab => None,
        }
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Defaults {
    program: String,
    emulation: Emulation,
    position: Position,
    disable_integration: bool,
}

impl Defaults {
    fn load() -> Self {
        settings::config_file("local-shell.json")
            .and_then(|path| settings::read_json(&path))
            .unwrap_or_default()
    }

    fn preferred<'a>(&self, items: &'a [(String, PathBuf)]) -> Option<&'a (String, PathBuf)> {
        items
            .iter()
            .find(|(name, _)| *name == self.program)
            .or_else(|| {
                items.iter().find(|(name, _)| {
                    matches!(
                        name.as_str(),
                        "PowerShell 7" | "Windows PowerShell" | "SHELL"
                    )
                })
            })
            .or_else(|| items.first())
    }

    fn launch(&self, program: String, path: PathBuf, cwd: PathBuf) -> Launch {
        Launch {
            program,
            addon: None,
            command: Command::new(path),
            emulation: self.emulation,
            cwd,
            integration: !self.disable_integration,
            axis: self.position.split().unwrap_or(SplitAxis::Rows),
            linked_files: None,
            restore: false,
        }
    }
}

#[derive(Clone)]
pub(super) struct OptionName(pub(super) String);
impl SelectItem for OptionName {
    type Value = String;
    fn value(&self) -> &String {
        &self.0
    }
    fn title(&self) -> SharedString {
        self.0.clone().into()
    }
}
pub(super) type Choices = Entity<SelectState<Vec<OptionName>>>;

struct Form {
    programs: Vec<(String, PathBuf)>,
    shell: Choices,
    emulation: Choices,
    program: Entity<InputState>,
    args: Entity<TextareaState>,
    folder: Entity<InputState>,
    defaults: Defaults,
    remember: bool,
    invalid: bool,
}

impl Form {
    fn new(
        programs: Vec<(String, PathBuf)>,
        defaults: Defaults,
        cwd: &Path,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut names: Vec<_> = programs
            .iter()
            .map(|(key, path)| OptionName(shells::title(key, Some(path))))
            .collect();
        names.push(OptionName(label("terminal.local.program_custom")));
        let selected = if defaults.program == label("terminal.local.program_custom") {
            programs.len()
        } else {
            programs
                .iter()
                .position(|(key, _)| *key == defaults.program)
                .unwrap_or_default()
        };
        let shell = cx.new(|cx| SelectState::new(names, Some(IndexPath::new(selected)), win, cx));
        let emulations = Emulation::ALL.map(|e| OptionName(e.term().into())).to_vec();
        let selected = Emulation::ALL
            .iter()
            .position(|e| *e == defaults.emulation)
            .unwrap_or_default();
        let emulation =
            cx.new(|cx| SelectState::new(emulations, Some(IndexPath::new(selected)), win, cx));
        cx.subscribe(&shell, |form, _, _: &SelectEvent<_>, cx| {
            form.invalid = false;
            cx.notify();
        })
        .detach();
        Self {
            programs,
            shell,
            emulation,
            program: cx.new(|cx| InputState::new(win, cx)),
            args: cx.new(|cx| TextareaState::new(win, cx).rows(2)),
            folder: cx.new(|cx| {
                InputState::new(win, cx).default_value(cwd.to_string_lossy().into_owned())
            }),
            defaults,
            remember: false,
            invalid: false,
        }
    }

    fn selected(&self, cx: &App) -> Option<&(String, PathBuf)> {
        let index = self.shell.read(cx).selected_index(cx)?;
        self.programs.get(index.row)
    }

    fn submit(&mut self, cx: &mut Context<Self>) -> Option<(Launch, Defaults)> {
        let cwd = PathBuf::from(self.folder.read(cx).value().as_str());
        let built_in = self.selected(cx);
        let (title, path) = built_in.cloned().unwrap_or_else(|| {
            let path = PathBuf::from(self.program.read(cx).value().as_str());
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (name, path)
        });
        if !path.is_absolute() || !cwd.is_absolute() {
            self.invalid = true;
            cx.notify();
            return None;
        }
        let term = self.emulation.read(cx).selected_value()?;
        let emulation = Emulation::ALL.into_iter().find(|e| e.term() == term)?;
        let mut defaults = self.defaults.clone();
        if self.remember && built_in.is_some() {
            defaults.program = title.clone();
            defaults.emulation = emulation;
        }
        let mut launch = defaults.launch(title, path, cwd);
        launch.emulation = emulation;
        let args = self.args.read(cx).value();
        launch.integration &= built_in.is_some() && args.is_empty();
        launch.command = launch.command.args(args.lines());
        Some((launch, defaults))
    }
}

impl Render for Form {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::scroll::ScrollableElement;
        let row = |key: &'static str, field: AnyElement| {
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().w(rems(9.)).flex_shrink_0().child(label(key)))
                .child(div().min_w_0().flex_1().child(field))
        };
        let select = |key: &'static str, state: &Choices| {
            itinavis_ui_components::ChoiceField::new(state, key, label(key)).into_any_element()
        };
        let input = |key: &'static str, state: &Entity<InputState>| {
            Input::new(state)
                .id(key)
                .small()
                .aria_label(label(key))
                .into_any_element()
        };
        let custom = self.selected(cx).is_none();
        let powershell = self
            .selected(cx)
            .is_some_and(|(_, p)| integration::is_powershell(p));
        div()
            .max_h(win.viewport_size().height * 0.6)
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(row(
                "terminal.local.program",
                select("terminal.local.program", &self.shell),
            ))
            .when(custom, |d| {
                d.child(row(
                    "terminal.local.program_path",
                    input("terminal.local.program_path", &self.program),
                ))
            })
            .child(row(
                "terminal.local.program_folder",
                input("terminal.local.program_folder", &self.folder),
            ))
            .child(row(
                "terminal.local.program_args",
                Textarea::new(&self.args)
                    .small()
                    .aria_label(label("terminal.local.program_args"))
                    .into_any_element(),
            ))
            .child(row(
                "terminal.emulation",
                select("terminal.emulation", &self.emulation),
            ))
            .child(row(
                "terminal.layout.position",
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(
                        [
                            (
                                Position::Below,
                                "terminal.layout.below",
                                IconName::PanelBottom,
                            ),
                            (
                                Position::Right,
                                "terminal.layout.right",
                                IconName::PanelRight,
                            ),
                            (Position::Tab, "terminal.layout.tab", IconName::PanelLeft),
                        ]
                        .map(|(position, key, icon)| {
                            Button::new(key)
                                .small()
                                .icon(icon)
                                .label(label(key))
                                .selected(self.defaults.position == position)
                                .on_click(cx.listener(move |form, _, _, cx| {
                                    form.defaults.position = position;
                                    cx.notify();
                                }))
                        }),
                    )
                    .into_any_element(),
            ))
            .when(powershell, |d| {
                d.child(
                    Checkbox::new("shell-integration")
                        .checked(!self.defaults.disable_integration)
                        .label(label("terminal.layout.integration"))
                        .on_change(cx.listener(|form, enabled, _, cx| {
                            form.defaults.disable_integration = !enabled;
                            cx.notify();
                        })),
                )
            })
            .when(!custom, |d| {
                d.child(
                    Checkbox::new("shell-default")
                        .checked(self.remember)
                        .label(label("terminal.local.program_remember"))
                        .on_change(cx.listener(|form, checked, _, cx| {
                            form.remember = *checked;
                            cx.notify();
                        })),
                )
            })
            .when(self.invalid, |d| {
                d.child(
                    div()
                        .text_color(cx.theme().danger)
                        .child(label("terminal.local.program_error")),
                )
            })
    }
}

impl FileSlot {
    pub(super) fn resumes_terminal(&self, split: Option<SplitAxis>) -> bool {
        if self.terminal_tab && self.session.is_none() && self.resume.is_none() {
            return split.is_none() && self.resume_state.get() == Some(tabs::TabState::Connecting);
        }
        split.is_none()
            && self.resume.as_ref().is_some_and(|r| {
                matches!(r, tabs::Resume::Local { .. } | tabs::Resume::Stream { .. })
                    && r.terminal_blocker().is_none()
            })
    }
}

impl Shell {
    pub(crate) fn saved_program_title(key: &str) -> String {
        shells::title(key, None)
    }

    /// Resolve the same system preference as a quick launch. Never scan PATH on the UI thread.
    pub(crate) fn preview_local_shell(cx: &mut Context<PopupMenu>) -> Option<Rc<OnceCell<String>>> {
        if !shells::PREVIEW_IN_MENU {
            return None;
        }
        let title = Rc::new(OnceCell::new());
        let preview = title.clone();
        let lookup = cx.background_spawn(async {
            let items = programs();
            let (key, path) = Defaults::load().preferred(&items)?;
            Some(shells::title(key, Some(path)))
        });
        cx.spawn(async move |menu, cx| {
            if let Some(name) = lookup.await {
                let _ = menu.update(cx, |_, cx| {
                    let _ = preview.set(name);
                    cx.notify();
                });
            }
        })
        .detach();
        Some(title)
    }

    pub(crate) fn program_names() -> Vec<String> {
        programs().into_iter().map(|(name, _)| name).collect()
    }

    pub(crate) fn resume(&self) -> Option<tabs::Resume> {
        if let Some(local) = &self.local {
            if let Some(plugin) = &local.addon {
                return Some(tabs::Resume::AddonTerminal {
                    plugin: plugin.clone(),
                    folder: self.local_folder().filter(|path| !network_path(path)),
                    emulation: local.emulation,
                });
            }
            return Some(tabs::Resume::Local {
                program: local.program.clone(),
                folder: self.local_folder().filter(|path| !network_path(path)),
                emulation: local.emulation,
                missing: false,
            });
        }
        self.stream_resume()
    }

    pub(crate) fn local_start(&self) -> Option<PathBuf> {
        self.local.as_ref().map(|launch| launch.cwd.clone())
    }

    pub(crate) fn local_folder(&self) -> Option<PathBuf> {
        let launch = self.local.as_ref()?;
        Some(
            self.parser
                .callbacks()
                .path
                .clone()
                .unwrap_or_else(|| launch.cwd.clone()),
        )
    }
}

#[derive(Clone, Copy)]
enum OpenMode {
    Choose,
    Tab,
    Remembered,
    New(Option<SplitAxis>),
}

impl Workspace {
    pub(crate) fn addon_terminal(
        &mut self,
        addon: &itinavis_plugins::Addon,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let empty = self.files.is_empty();
        if empty {
            self.first_tab(remote::channels::terminal_location(), win, cx);
            self.files.get_mut(&self.active).unwrap().resume = Some(tabs::Resume::AddonTerminal {
                plugin: addon.id.clone(),
                folder: Some(self.local.path.clone()),
                emulation: Default::default(),
            });
        }
        self.launch_addon(addon, empty, win, cx);
    }

    /// A restored extension may only run from an explicit click. Always use
    /// the program from the current registry, never a path from the layout.
    pub(crate) fn launch_addon(
        &mut self,
        addon: &itinavis_plugins::Addon,
        restore: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = &self.files[&self.active];
        let (cwd, emulation) = if restore {
            let Some(tabs::Resume::AddonTerminal {
                plugin,
                folder,
                emulation,
            }) = &slot.resume
            else {
                return;
            };
            if plugin != &addon.id || slot.resume_state.get().is_some() {
                return;
            }
            let cwd = folder
                .as_ref()
                .filter(|p| p.is_absolute() && !network_path(p))
                .unwrap_or(&self.local.path)
                .clone();
            (cwd, *emulation)
        } else {
            (
                self.local_directory(self.active, cx),
                Defaults::default().emulation,
            )
        };
        let mut launch = Defaults::default().launch(
            addon.name(self.settings.language).to_owned(),
            addon.program.clone(),
            cwd,
        );
        launch.addon = Some(addon.id.clone());
        launch.restore = restore;
        if restore {
            launch.linked_files = slot.resume_view.as_ref().and_then(|v| v.linked_files);
        }
        launch.emulation = emulation;
        launch.integration = false;
        self.launch_local(self.active, launch, None, None, win, cx);
    }

    fn local_directory(&self, id: PaneId, cx: &App) -> PathBuf {
        let slot = &self.files[&id];
        let folder = slot.pane.read(cx).folder();
        if !folder.source.is_remote() {
            return if slot.pane.read(cx).is_computer() {
                self.local.path.clone()
            } else {
                folder.path.clone()
            };
        }
        slot.shell
            .as_ref()
            .and_then(|s| s.read(cx).local_folder())
            .unwrap_or_else(|| self.local.path.clone())
    }

    pub(crate) fn local_terminal_dialog(
        &self,
        id: PaneId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_local_terminal(id, None, None, win, cx);
    }

    pub(crate) fn local_terminal_here(&self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        self.choose_local_terminal(id, Some(true), None, win, cx);
    }

    /// Only known system shells are restarted. Never deserialize a command
    /// line or replay an argument, process input, or previous terminal output.
    pub(crate) fn restore_local_terminal(
        &self,
        id: PaneId,
        linked_files: Option<EntityId>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(tabs::Resume::Local {
            program,
            folder: Some(cwd),
            emulation,
            missing: false,
        }) = slot.resume.clone()
        else {
            return;
        };
        if !slot.resumes_terminal(None) || !cwd.is_absolute() || network_path(&cwd) {
            return;
        }
        let anchor = slot.pane.entity_id();
        slot.set_resume_state(Some(tabs::TabState::Connecting), cx);
        let lookup = cx.background_spawn(async move {
            let (_, path) = programs().into_iter().find(|(name, _)| name == &program)?;
            let mut launch = Defaults::load().launch(program, path, cwd);
            launch.emulation = emulation;
            launch.linked_files = linked_files;
            launch.restore = true;
            Some(launch)
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = lookup.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                let Some(slot) = w
                    .files
                    .get_mut(&id)
                    .filter(|s| s.pane.entity_id() == anchor)
                else {
                    return;
                };
                let Some(tabs::Resume::Local { missing, .. }) = &mut slot.resume else {
                    return;
                };
                if let Some(launch) = result {
                    w.launch_local(id, launch, None, None, win, cx);
                } else {
                    *missing = true;
                    slot.set_resume_state(None, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn start_local_terminal(
        &self,
        both: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = &self.files[&self.active].pane;
        if both
            && let Some(id) = std::iter::once(self.active)
                .chain(self.recent.iter().rev().copied())
                .find(|&id| {
                    let Some(shell) = self.files.get(&id).and_then(|s| s.shell.as_ref()) else {
                        return false;
                    };
                    let shell = shell.read(cx);
                    shell.local.is_some()
                        && shell.running()
                        && !shell.locked()
                        && (id == self.active
                            || (shell.linked_files == Some(pane.entity_id())
                                && shell.reported_folder().is_ok()
                                && shell.local_folder().as_ref()
                                    == Some(&pane.read(cx).folder().path)))
                })
        {
            let owner = cx.weak_entity();
            win.defer(cx, move |win, cx| {
                let _ = owner.update(cx, |w, cx| w.show_files_and_terminal(id, win, cx));
            });
        } else {
            self.choose_local_terminal(self.active, Some(both), None, win, cx);
        }
    }

    pub(crate) fn choose_local_terminal(
        &self,
        id: PaneId,
        startup: Option<bool>,
        directory: Option<PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = match startup {
            Some(true) => OpenMode::Remembered,
            Some(false) => OpenMode::Tab,
            None => OpenMode::Choose,
        };
        self.open_local(id, mode, directory, win, cx);
    }

    /// The new-tab/split menus explicitly choose the placement, independently
    /// of the last choice in the shell launcher.
    pub(crate) fn new_local_shell(
        &self,
        id: PaneId,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.files.contains_key(&id) {
            self.open_local(id, OpenMode::New(split), None, win, cx);
        }
    }

    fn open_local(
        &self,
        id: PaneId,
        mode: OpenMode,
        directory: Option<PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::LocalTerminal) {
            return;
        }
        let cwd = directory.unwrap_or_else(|| self.local_directory(id, cx));
        let anchor = self.files[&id].pane.entity_id();
        let job = cx.background_spawn(async { (programs(), Defaults::load()) });
        cx.spawn_in(win, async move |workspace, cx| {
            let (items, mut defaults) = job.await;
            let _ = workspace.update_in(cx, |w, win, cx| {
                if w.files
                    .get(&id)
                    .is_none_or(|s| s.pane.entity_id() != anchor)
                {
                    return;
                }
                if !matches!(mode, OpenMode::Choose)
                    && let Some((title, path)) = defaults.preferred(&items)
                {
                    let launch = defaults.launch(title.clone(), path.clone(), cwd);
                    let split = match mode {
                        OpenMode::New(split) => split,
                        OpenMode::Remembered if w.mode == view::WorkMode::LocalBoth => {
                            Some(launch.axis)
                        }
                        OpenMode::Remembered => defaults.position.split(),
                        _ => None,
                    };
                    w.launch_local(id, launch, None, split, win, cx);
                    return;
                }
                if let Some(tabs::Resume::Local {
                    program,
                    emulation,
                    missing,
                    ..
                }) = &w.files[&id].resume
                {
                    defaults.program = if *missing {
                        label("terminal.local.program_custom")
                    } else {
                        program.clone()
                    };
                    defaults.emulation = *emulation;
                }
                let form = cx.new(|cx| Form::new(items, defaults, &cwd, win, cx));
                let owner = cx.weak_entity();
                win.open_alert_dialog(cx, move |dialog, win, _| {
                    let owner = owner.clone();
                    let form = form.clone();
                    dialog
                        .confirm()
                        .width(win.rem_size() * 33.)
                        .title(label("terminal.local.terminal"))
                        .footer(commands::buttons("common.start"))
                        .child(form.clone())
                        .on_ok(move |_, win, cx| {
                            let Some((launch, defaults)) = form.update(cx, |f, cx| f.submit(cx))
                            else {
                                return false;
                            };
                            let _ = owner.update(cx, |w, cx| {
                                if w.files
                                    .get(&id)
                                    .is_some_and(|s| s.pane.entity_id() == anchor)
                                {
                                    let split = defaults
                                        .position
                                        .split()
                                        .filter(|_| w.files[&id].resume.is_none());
                                    w.launch_local(id, launch, Some(defaults), split, win, cx);
                                }
                            });
                            true
                        })
                });
            });
        })
        .detach();
    }

    pub(crate) fn clone_local_terminal(
        &self,
        id: PaneId,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(terminal) = self.files[&id].shell.as_ref() else {
            return;
        };
        if let Some(profile) = terminal.read(cx).stream.clone() {
            self.open_stream(id, profile, split, win, cx);
        } else if let Some(mut launch) = terminal.read(cx).local.clone() {
            launch.cwd = self.local_directory(id, cx);
            launch.restore = false;
            launch.linked_files = None;
            self.launch_local(id, launch, None, split, win, cx);
        }
    }

    fn launch_local(
        &self,
        id: PaneId,
        mut launch: Launch,
        defaults: Option<Defaults>,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = self.files[&id].pane.entity_id();
        let resuming = launch.restore || self.files[&id].resumes_terminal(split);
        if resuming {
            self.files[&id].set_resume_state(Some(tabs::TabState::Connecting), cx);
        }
        if !launch.restore && !self.files[&id].pane.read(cx).folder().source.is_remote() {
            launch.linked_files = Some(anchor);
        }
        let path = settings::config_file("local-shell.json");
        let job = cx.background_spawn(async move {
            let terminal = launch.open()?;
            let save_error =
                defaults.and_then(|pref| path.and_then(|p| settings::write_json(&p, &pref)).err());
            Ok::<_, io::Error>((terminal, launch, save_error))
        });
        cx.spawn_in(win, async move |workspace, cx| {
            let opened = job.await;
            let _ = workspace.update_in(cx, |w, win, cx| {
                if w.files
                    .get(&id)
                    .is_none_or(|s| s.pane.entity_id() != anchor)
                {
                    return;
                }
                if resuming {
                    w.files[&id].set_resume_state(None, cx);
                }
                let ((terminal, token), launch, save_error) = match opened {
                    Ok(t) => t,
                    Err(error) => {
                        w.notice = Some(format!(
                            "{} · {error}",
                            label("terminal.local.program_failed")
                        ));
                        cx.notify();
                        return;
                    }
                };
                if let Some(e) = save_error {
                    w.settings_error = Some(e.to_string());
                }
                let restore = launch.restore;
                if restore
                    && !match (&w.files[&id].resume, &launch.addon) {
                        (Some(tabs::Resume::Local { .. }), None) => true,
                        (Some(tabs::Resume::AddonTerminal { plugin, .. }), Some(id)) => {
                            plugin == id
                        }
                        _ => false,
                    }
                {
                    return;
                }
                let parent = cx.weak_entity();
                let shell = cx.new(|cx| {
                    let mut view = Shell::new(terminal, launch.title(), parent, cx);
                    view.linked_files = launch.linked_files;
                    view.file_axis = split.unwrap_or(launch.axis);
                    view.configure_new_terminal(&w.settings, cx);
                    let directory = view.parser.callbacks_mut();
                    directory.powershell = token;
                    directory.wsl = launch.program == "WSL";
                    directory.local = true;
                    directory.host = Some(
                        std::env::var("COMPUTERNAME")
                            .or_else(|_| std::env::var("HOSTNAME"))
                            .unwrap_or_default(),
                    );
                    view.local = Some(launch);
                    view
                });
                if restore || (resuming && w.files[&id].connection_lost(cx)) {
                    let slot = w.files.get_mut(&id).unwrap();
                    slot.resume = None;
                    slot.resume_view = None;
                    slot.terminal_tab = true;
                    slot.shell = Some(shell);
                    if id == w.active {
                        w.focus_command(win, cx);
                    }
                    cx.notify();
                } else {
                    w.add_terminal_tab(id, shell, split, win, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn add_terminal_tab(
        &mut self,
        id: PaneId,
        shell: Entity<Shell>,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = remote::channels::terminal_location();
        self.dismiss_preview();
        self.expanded = false;
        if self
            .files
            .get(&id)
            .is_some_and(|s| s.resumes_terminal(split))
        {
            self.files.get_mut(&id).unwrap().resume = None;
            self.activate(id, cx);
        } else if let Some(axis) = split {
            self.solo = false;
            let tab = self.split_leaf(id, axis);
            self.add_files(tab, folder, win, cx);
            self.activate(tab, cx);
        } else {
            self.create_tab(id, Some(folder), win, cx);
        }
        let slot = self.files.get_mut(&self.active).unwrap();
        slot.shell = Some(shell);
        slot.terminal_tab = true;
        self.focus_command(win, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Defaults, PathBuf, reported_path};

    #[test]
    fn quick_launch_prefers_the_saved_shell_then_an_available_default() {
        let items = [
            ("Git Bash".to_owned(), PathBuf::from("bash.exe")),
            (
                "Windows PowerShell".to_owned(),
                PathBuf::from("powershell.exe"),
            ),
            ("CMD".to_owned(), PathBuf::from("cmd.exe")),
        ];
        let mut defaults = Defaults {
            program: "CMD".into(),
            ..Default::default()
        };
        assert_eq!(defaults.preferred(&items), Some(&items[2]));
        defaults.program = "uninstalled".into();
        assert_eq!(defaults.preferred(&items), Some(&items[1]));
        assert_eq!(defaults.preferred(&items[..1]), Some(&items[0]));
        assert!(defaults.preferred(&[]).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn login_shell_name_is_resolved_again_on_restore() {
        let Some(path) = std::env::var_os("SHELL")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_file())
        else {
            return;
        };
        let programs = super::programs();
        let defaults = Defaults::default();
        let (key, shell) = defaults.preferred(&programs).unwrap();
        assert_eq!(shell, &path);
        let launch = defaults.launch(key.clone(), shell.clone(), PathBuf::from("/"));
        let title = path.file_name().unwrap().to_string_lossy();
        assert_eq!(launch.title(), title);
        let restored = super::programs()
            .into_iter()
            .find(|(name, _)| *name == launch.program)
            .unwrap();
        assert_eq!(
            defaults
                .launch(restored.0, restored.1, PathBuf::from("/"))
                .title(),
            title
        );
    }
    #[test]
    fn rejects_network_or_relative_reports() {
        for path in [
            "../fake",
            "//server/share",
            r"\\server\share",
            "C:/../etc",
            "/tmp/file\r",
        ] {
            assert!(reported_path(path).is_none());
        }
        #[cfg(windows)]
        assert_eq!(
            reported_path("/C:/work/a b"),
            Some(PathBuf::from(r"C:\work\a b"))
        );
        #[cfg(unix)]
        assert_eq!(reported_path("/work/a b"), Some(PathBuf::from("/work/a b")));
    }
}
