use super::*;
use gpui_kit::component::{
    IndexPath,
    checkbox::Checkbox,
    input::{Textarea, TextareaState},
    select::{Select, SelectEvent, SelectItem, SelectState},
};
use itinavis_local::{Command, Terminal};
use std::io;

#[derive(Clone, Debug)]
pub(super) struct Launch {
    pub(super) cwd: PathBuf,
    command: Command,
    emulation: Emulation,
    title: String,
}

impl Launch {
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
            "powershell" | "pwsh" => Some(
                format!("Set-Location -LiteralPath '{}'\r", path.replace('\'', "''")).into_bytes(),
            ),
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

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Defaults {
    program: String,
    emulation: Emulation,
}

fn programs() -> Vec<(String, PathBuf)> {
    let mut list = Vec::new();
    let mut add = |name: &str, path: PathBuf| {
        if path.is_absolute() && path.is_file() && !list.iter().any(|(_, p)| p == &path) {
            list.push((name.to_owned(), path));
        }
    };
    #[cfg(windows)]
    {
        let windows = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let system = windows.join("System32");
        if let Some(program_files) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
            add("PowerShell 7", program_files.join(r"PowerShell\7\pwsh.exe"));
            add("Git Bash", program_files.join(r"Git\bin\bash.exe"));
        }
        add(
            "Windows PowerShell",
            system.join(r"WindowsPowerShell\v1.0\powershell.exe"),
        );
        add(
            "CMD",
            std::env::var_os("COMSPEC")
                .map(PathBuf::from)
                .unwrap_or_else(|| system.join("cmd.exe")),
        );
        add("WSL", system.join("wsl.exe"));
        add("MSYS2", PathBuf::from(r"C:\msys64\usr\bin\bash.exe"));
    }
    #[cfg(unix)]
    if let Some(shell) = std::env::var_os("SHELL") {
        add("SHELL", shell.into());
    }
    if let Some(paths) = std::env::var_os("PATH") {
        #[cfg(windows)]
        let names = ["pwsh.exe"];
        #[cfg(unix)]
        let names = ["bash", "zsh", "fish", "sh", "pwsh"];
        for name in names {
            if let Some(path) = std::env::split_paths(&paths)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(name))
                .find(|path| path.is_file())
            {
                add(name, path);
            }
        }
    }
    #[cfg(unix)]
    add("sh", PathBuf::from("/bin/sh"));
    list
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
            .map(|(name, _)| OptionName(name.clone()))
            .collect();
        names.push(OptionName(label("local_program_custom")));
        let selected = names
            .iter()
            .position(|item| item.0 == defaults.program)
            .unwrap_or_default();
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
            remember: false,
            invalid: false,
        }
    }

    fn selected(&self, cx: &App) -> Option<&(String, PathBuf)> {
        let name = self.shell.read(cx).selected_value()?;
        self.programs.iter().find(|(n, _)| n == name)
    }

    fn submit(&mut self, cx: &mut Context<Self>) -> Option<(Launch, Option<Defaults>)> {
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
        let command = Command::new(path).args(self.args.read(cx).value().lines());
        let defaults = (self.remember && built_in.is_some()).then(|| Defaults {
            program: title.clone(),
            emulation,
        });
        Some((
            Launch {
                title,
                cwd,
                command,
                emulation,
            },
            defaults,
        ))
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = |key: &'static str, field: AnyElement| {
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().w(rems(9.)).flex_shrink_0().child(label(key)))
                .child(div().min_w_0().flex_1().child(field))
        };
        let select = |key: &'static str, state: &Choices| {
            Select::new(state)
                .id(key)
                .small()
                .accessibility_label(label(key))
                .into_any_element()
        };
        let input = |key: &'static str, state: &Entity<InputState>| {
            Input::new(state)
                .id(key)
                .small()
                .aria_label(label(key))
                .into_any_element()
        };
        let custom = self.selected(cx).is_none();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(row("local_program", select("local_program", &self.shell)))
            .when(custom, |d| {
                d.child(row(
                    "local_program_path",
                    input("local_program_path", &self.program),
                ))
            })
            .child(row(
                "local_program_folder",
                input("local_program_folder", &self.folder),
            ))
            .child(row(
                "local_program_args",
                Textarea::new(&self.args)
                    .small()
                    .aria_label(label("local_program_args"))
                    .into_any_element(),
            ))
            .child(row(
                "terminal_emulation",
                select("terminal_emulation", &self.emulation),
            ))
            .when(!custom, |d| {
                d.child(
                    Checkbox::new("shell-default")
                        .checked(self.remember)
                        .label(label("local_program_remember"))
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
                        .child(label("local_program_error")),
                )
            })
    }
}

impl Shell {
    pub(crate) fn program_names() -> Vec<String> {
        programs().into_iter().map(|(name, _)| name).collect()
    }

    pub(crate) fn resume(&self) -> Option<tabs::Resume> {
        if let Some(local) = &self.local {
            return Some(tabs::Resume::Local {
                program: local.title.clone(),
                folder: self.local_folder(),
                emulation: local.emulation,
                missing: false,
            });
        }
        self.stream_resume()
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

impl Workspace {
    fn local_directory(&self, id: PaneId, cx: &App) -> PathBuf {
        let slot = &self.files[&id];
        let folder = slot.pane.read(cx).folder();
        if !folder.source.is_remote() {
            return folder.path.clone();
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

    pub(crate) fn start_local_terminal(
        &self,
        both: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_local_terminal(self.active, Some(both), None, win, cx);
    }

    pub(crate) fn choose_local_terminal(
        &self,
        id: PaneId,
        startup: Option<bool>,
        directory: Option<PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cwd = directory.unwrap_or_else(|| self.local_directory(id, cx));
        let anchor = self.files[&id].pane.entity_id();
        let path = settings::config_file("local-shell.json");
        let job = cx.background_spawn(async move {
            let defaults = path
                .and_then(|path| settings::read_json::<Defaults>(&path))
                .unwrap_or_default();
            (programs(), defaults)
        });
        cx.spawn_in(win, async move |workspace, cx| {
            let (items, mut defaults) = job.await;
            let _ = workspace.update_in(cx, |w, win, cx| {
                if w.files
                    .get(&id)
                    .is_none_or(|s| s.pane.entity_id() != anchor)
                {
                    return;
                }
                if let Some(both) = startup
                    && let Some((title, path)) = items
                        .iter()
                        .find(|(name, _)| *name == defaults.program)
                        .or_else(|| {
                            items.iter().find(|(name, _)| {
                                matches!(
                                    name.as_str(),
                                    "PowerShell 7" | "Windows PowerShell" | "SHELL"
                                )
                            })
                        })
                        .or_else(|| items.first())
                {
                    let launch = Launch {
                        command: Command::new(path),
                        cwd,
                        title: title.clone(),
                        emulation: defaults.emulation,
                    };
                    w.launch_local(id, launch, None, both.then_some(SplitAxis::Rows), win, cx);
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
                        label("local_program_custom")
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
                        .title(label("local_terminal"))
                        .button_props(commands::buttons("start"))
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
                                    w.launch_local(id, launch, defaults, None, win, cx);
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
            self.launch_local(id, launch, None, split, win, cx);
        }
    }

    fn launch_local(
        &self,
        id: PaneId,
        launch: Launch,
        defaults: Option<Defaults>,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = self.files[&id].pane.entity_id();
        let path = settings::config_file("local-shell.json");
        let job = cx.background_spawn(async move {
            let terminal = Terminal::open(&launch.command, &launch.cwd, launch.emulation)?;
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
                let (terminal, launch, save_error) = match opened {
                    Ok(t) => t,
                    Err(error) => {
                        w.notice = Some(format!("{} · {error}", label("local_program_failed")));
                        cx.notify();
                        return;
                    }
                };
                if let Some(e) = save_error {
                    w.settings_error = Some(e.to_string());
                }
                let parent = cx.weak_entity();
                let shell = cx.new(|cx| {
                    let mut view = Shell::new(terminal, launch.title.clone(), parent, cx);
                    view.local = Some(launch);
                    view.scheme = w.settings.scheme;
                    let directory = view.parser.callbacks_mut();
                    directory.local = true;
                    directory.host = Some(
                        std::env::var("COMPUTERNAME")
                            .or_else(|_| std::env::var("HOSTNAME"))
                            .unwrap_or_default(),
                    );
                    view
                });
                w.add_terminal_tab(id, shell, split, win, cx);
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
        if self.files.get(&id).is_some_and(|s| {
            matches!(
                s.resume,
                Some(tabs::Resume::Local { .. } | tabs::Resume::Stream { .. })
            )
        }) && split.is_none()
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
    use super::{PathBuf, reported_path};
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
