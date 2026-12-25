//! Named layouts are opt-in. Remote, device and process tabs reopen as
//! inactive placeholders. Opening a layout cannot execute commands or sign in.
use super::*;
mod providers;
#[cfg(test)]
mod tests;
use itinavis_plugins::{Plugin, enabled};
use itinavis_terminal::Emulation;
use std::io;

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Resume {
    Server {
        profile: Option<u64>,
        /// Protocol ID only, never a URL, user name, command, or credential.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plugin: Option<String>,
        terminal: bool,
        files: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<PathBuf>,
        #[serde(skip)]
        caption: Option<remote::ProfileLabel>,
    },
    Local {
        program: String,
        folder: Option<PathBuf>,
        emulation: Emulation,
        #[serde(skip)]
        missing: bool,
    },
    Stream {
        protocol: String,
        device: Option<PathBuf>,
        #[serde(skip)]
        missing: bool,
    },
    AddonFiles {
        plugin: String,
        archive: Option<PathBuf>,
        folder: PathBuf,
    },
    AddonTerminal {
        plugin: String,
        folder: Option<PathBuf>,
        emulation: Emulation,
    },
    Hidden,
}

impl Resume {
    fn terminal_blocker_with(&self, has: impl Fn(Plugin) -> bool) -> Option<&'static str> {
        if !matches!(self, Self::Local { .. } | Self::Stream { .. }) {
            return None;
        }
        if !has(Plugin::Terminal) {
            return Some(Plugin::Terminal.id());
        }
        match self {
            Self::Local { .. } if !has(Plugin::LocalTerminal) => Some(Plugin::LocalTerminal.id()),
            Self::Stream { protocol, .. } => match Shell::stream_provider(protocol) {
                Some(provider) if has(provider) => None,
                Some(provider) => Some(provider.id()),
                None => Some("stream"),
            },
            _ => None,
        }
    }

    pub(crate) fn terminal_blocker(&self) -> Option<&'static str> {
        self.terminal_blocker_with(|plugin| match plugin {
            Plugin::Terminal | Plugin::LocalTerminal => enabled(plugin),
            _ => itinavis_plugins::menu_action(plugin, "Stream"),
        })
    }

    pub(crate) fn capture(slot: &FileSlot, cx: &App) -> Option<Self> {
        // Never save a privileged tab or its path in automatic or named layouts.
        if slot.is_elevated(cx) {
            return None;
        }
        if let Some(resume) = &slot.resume {
            return Some(resume.clone());
        }
        if slot.shell.as_ref().is_some_and(|s| s.read(cx).locked()) {
            return Some(Self::Hidden);
        }
        if let Some(session) = &slot.session {
            return Some(Self::Server {
                profile: session.profile,
                plugin: session
                    .tab_plugin(!slot.terminal_tab)
                    .map(|p| p.id().to_owned()),
                files: !slot.terminal_tab,
                terminal: slot.shell.is_some(),
                folder: (session.profile.is_some()
                    && session.has_ssh_transport()
                    && !slot.terminal_tab)
                    .then(|| {
                        remote::saved_sftp_path(&slot.pane.read(cx).folder().host_folder().path)
                    })
                    .flatten(),
                caption: None,
            });
        }
        if let Some((plugin, archive, folder)) =
            itinavis_files::addon::snapshot(&slot.pane.read(cx).folder().host_folder())
        {
            return Some(Self::AddonFiles {
                plugin: plugin.to_owned(),
                archive,
                folder,
            });
        }
        slot.shell.as_ref()?.read(cx).resume()
    }
    pub(crate) fn caption(&self) -> String {
        match self {
            Self::Server {
                caption, profile, ..
            } => caption
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| match profile {
                    Some(id) => format!("{} · {id}", label("snapshot.missing")),
                    None => label("snapshot.unsaved"),
                }),
            Self::Local {
                program, missing, ..
            } => {
                let program = Shell::saved_program_title(program);
                if *missing {
                    format!("{} · {program}", label("snapshot.missing"))
                } else {
                    program
                }
            }
            Self::Stream {
                protocol,
                device,
                missing,
            } => {
                let name = device.as_ref().map_or_else(
                    || protocol.clone(),
                    |d| format!("{protocol} · {}", d.display()),
                );
                if *missing {
                    format!("{} · {name}", label("snapshot.missing"))
                } else {
                    name
                }
            }
            Self::AddonFiles { plugin, .. } | Self::AddonTerminal { plugin, .. } => {
                self.addon().map_or_else(
                    || plugin.clone(),
                    |a| a.name(&gpui_kit::component::locale()).to_owned(),
                )
            }
            Self::Hidden => label("snapshot.hidden"),
        }
    }
    pub(crate) fn view(
        &self,
        id: PaneId,
        progress: Option<TabState>,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        let server = match self {
            Self::Server {
                files,
                terminal,
                profile,
                ..
            } => Some((remote::saved_mode_key(*files, *terminal), profile.is_some())),
            _ => None,
        };
        let blocker = self.blocker();
        let blocked = blocker.is_some();
        let addon = matches!(self, Self::AddonFiles { .. } | Self::AddonTerminal { .. });
        let restore = self.clone();
        let review = Button::new(("snapshot-review", id))
            .small()
            .disabled(progress.is_some() || blocked)
            .label(label(if addon {
                "plugins.run"
            } else {
                "snapshot.review"
            }))
            .on_click(cx.listener(move |w, _, win, cx| {
                if blocked || !w.files.contains_key(&id) {
                    return;
                }
                w.activate(id, cx);
                match &restore {
                    Self::Server { .. } => w.review_saved_profile(id, &restore, win, cx),
                    Self::Local { folder, .. } => w.choose_local_terminal(
                        id,
                        None,
                        folder.clone().filter(|p| restorable(p)),
                        win,
                        cx,
                    ),
                    Self::Stream { .. } => w.stream_dialog(id, win, cx),
                    Self::AddonTerminal { .. } | Self::AddonFiles { .. } => {
                        w.resume_addon(id, win, cx)
                    }
                    Self::Hidden => {}
                }
            }));
        let actions = div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap_2()
            .max_w_full()
            .when_some(server, |d, (_, saved)| {
                d.child(
                    Button::new(("snapshot-connect", id))
                        .primary()
                        .small()
                        .disabled(!saved || progress.is_some())
                        .label(label("snapshot.connect"))
                        .on_click(cx.listener(move |w, _, win, cx| {
                            w.connect_restored_tab(id, win, cx);
                        })),
                )
            })
            .child(review);
        let body = div()
            .flex()
            .flex_col()
            .w_full()
            .min_h_full()
            .justify_center()
            .items_center()
            .gap_2()
            .p_3()
            .text_sm()
            .child(div().max_w_full().truncate().child(self.caption()))
            .when_some(server, |d, (mode, _)| {
                d.child(div().text_color(cx.theme().muted_foreground).child(format!(
                    "{} · {}",
                    label(mode),
                    label(match progress {
                        Some(TabState::Waiting) => "ssh.prompt.needs_reply",
                        Some(_) => "ssh.connecting",
                        None => "snapshot.offline",
                    })
                )))
            })
            .when_some(
                match self {
                    Self::Server {
                        folder: Some(path), ..
                    } => remote::saved_sftp_path(path),
                    Self::AddonFiles {
                        archive, folder, ..
                    } => Some(archive.clone().unwrap_or_else(|| folder.clone())),
                    Self::AddonTerminal { folder, .. } => folder.clone(),
                    _ => None,
                },
                |d, path| {
                    d.child(
                        div()
                            .max_w_full()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(path.display().to_string()),
                    )
                },
            )
            .when_some(blocker, |d, plugin| {
                let reason = itinavis_plugins::registry()
                    .entries()
                    .iter()
                    .find(|e| e.id == plugin && e.status != "ready")
                    .map(crate::plugin_settings::status)
                    .unwrap_or_else(|| label("plugins.unavailable"));
                d.child(
                    div()
                        .id(("snapshot-plugin", id))
                        .test_support()
                        .text_color(cx.theme().danger)
                        .child(format!("{} {plugin}", label("snapshot.plugin_required"))),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(reason),
                )
            })
            .when(blocker.is_none() && !matches!(self, Self::Hidden), |d| {
                d.when(server.is_none() && !addon, |d| {
                    d.child(label(if progress.is_some() {
                        "ssh.connecting"
                    } else {
                        "snapshot.manual"
                    }))
                })
                .child(actions)
            });
        div()
            .id(("snapshot-body", id))
            .size_full()
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }
}

type Library = BTreeMap<String, Vec<SavedLayout>>;

fn store(path: &std::path::Path, name: String, windows: Vec<SavedLayout>) -> io::Result<()> {
    if windows.is_empty()
        || windows.len() > 64
        || windows.iter().any(|w| {
            !w.valid() || w.groups.len() > 256 || w.groups.values().any(|g| g.tabs.len() > 512)
        })
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    static SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SAVE.lock().unwrap_or_else(|e| e.into_inner());
    let mut existing: Library = settings::read_json(path)?;
    if existing.contains_key(&name) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if existing
        .values()
        .flatten()
        .any(|w| w.version != 1 || !w.valid())
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    existing.insert(name, windows);
    settings::write_json(path, &existing)
}

fn load(path: &std::path::Path, catalog: &std::path::Path) -> io::Result<Library> {
    let mut data: Library = settings::read_json(path)?;
    let names = remote::profile_labels(catalog).unwrap_or_default();
    let ports = std::cell::OnceCell::new();
    let programs = std::cell::OnceCell::new();
    for windows in data.values_mut() {
        if windows.is_empty()
            || windows.len() > 64
            || windows.iter().any(|w| {
                w.version != 1
                    || !w.valid()
                    || w.groups.len() > 256
                    || w.groups.values().any(|g| g.tabs.len() > 512)
            })
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for tab in windows
            .iter_mut()
            .flat_map(|w| w.groups.values_mut())
            .flat_map(|g| &mut g.tabs)
        {
            if let Some(resume) = &mut tab.resume {
                resume.refresh_profile(&names);
            }
            if tab.resume.as_ref().is_some_and(|r| r.blocker().is_some()) {
                continue;
            }
            match &mut tab.resume {
                Some(Resume::Local {
                    program, missing, ..
                }) => *missing = !programs.get_or_init(Shell::program_names).contains(program),
                Some(Resume::Stream {
                    protocol,
                    device: Some(port),
                    missing,
                }) if Shell::stream_provider(protocol) == Some(Plugin::Serial) => {
                    *missing = !ports
                        .get_or_init(|| itinavis_local::transport::ports().unwrap_or_default())
                        .contains(port);
                }
                _ => {}
            }
        }
    }
    Ok(data)
}

impl Workspace {
    pub(crate) fn save_named(&self, win: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(win, cx));
        let focus = input.clone();
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let owner = owner.clone();
            let input = input.clone();
            d.confirm()
                .title(label("snapshot.save"))
                .footer(commands::buttons("layout.save"))
                .child(label("snapshot.hint"))
                .child(
                    Input::new(&input)
                        .id("snapshot-name")
                        .aria_label(label("snapshot.name")),
                )
                .on_ok(move |_, _, cx| {
                    let name = input.read(cx).value().trim().to_owned();
                    if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                        return false;
                    }
                    let _ = owner.update(cx, |w, cx| {
                        let mut layouts = vec![w.capture_layout(true, cx)];
                        for workspace in Self::other_workspaces(cx) {
                            layouts.push(workspace.read(cx).capture_layout(true, cx));
                        }
                        let path = settings::config_file("workspaces.json");
                        let job = cx.background_spawn(async move { store(&path?, name, layouts) });
                        cx.spawn(async move |owner, cx| {
                            let result = job.await;
                            let _ = owner.update(cx, |w, cx| {
                                w.notice = Some(match result {
                                    Ok(()) => label("snapshot.saved"),
                                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                                        label("snapshot.duplicate")
                                    }
                                    Err(e) => e.to_string(),
                                });
                                cx.notify();
                            });
                        })
                        .detach();
                    });
                    true
                })
        });
        win.on_next_frame(move |win, cx| focus.update(cx, |f, cx| f.focus(win, cx)));
    }

    pub(crate) fn open_named(&self, win: &mut Window, cx: &mut Context<Self>) {
        let path = settings::config_file("workspaces.json");
        let catalog = settings::config_file("ssh-profiles.json");
        let job = cx.background_spawn(async move { load(&path?, &catalog?) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                let library = match result {
                    Ok(data) if !data.is_empty() => data,
                    other => {
                        w.notice = Some(
                            other
                                .err()
                                .map_or_else(|| label("snapshot.empty"), |e| e.to_string()),
                        );
                        cx.notify();
                        return;
                    }
                };
                let names = library
                    .iter()
                    .map(|(name, windows)| (name.clone(), windows.len()))
                    .collect::<Vec<_>>();
                let library = std::rc::Rc::new(std::cell::RefCell::new(library));
                let owner = cx.weak_entity();
                win.open_alert_dialog(cx, move |d, _, _| {
                    let mut list = div()
                        .id("saved-layouts")
                        .flex()
                        .flex_col()
                        .gap_2()
                        .max_h(rems(14.))
                        .overflow_y_scroll();
                    for (i, (name, count)) in names.iter().enumerate() {
                        let name = name.clone();
                        let owner = owner.clone();
                        let library = library.clone();
                        list = list.child(
                            Button::new(("snapshot", i))
                                .label(format!("{name} · {count}"))
                                .on_click(move |_, win, cx| {
                                    let Some(windows) = library.borrow_mut().remove(&name) else {
                                        return;
                                    };
                                    win.close_dialog(cx);
                                    let _ = owner.update(cx, |w, cx| w.restore_named(windows, cx));
                                }),
                        );
                    }
                    d.title(label("snapshot.open"))
                        .child(label("snapshot.open_hint"))
                        .child(list)
                });
            });
        })
        .detach();
    }

    fn restore_named(&self, windows: Vec<SavedLayout>, cx: &mut Context<Self>) {
        // Keep the initiating window and any active background operations alive.
        for saved in windows.into_iter().rev() {
            let open = self.open_saved_window(&saved, cx);
            cx.spawn(async move |owner, cx| match open.await {
                Ok((handle, w)) => {
                    let _ = handle.update(cx, |_, win, cx| {
                        w.update(cx, |w, cx| {
                            w.install_layout(saved, true, win, cx);
                            win.focus(&w.focus, cx);
                        });
                    });
                }
                Err(e) => {
                    let _ = owner.update(cx, |w, cx| {
                        w.notice = Some(e.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }
}
