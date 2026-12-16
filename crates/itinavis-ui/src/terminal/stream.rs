use super::*;
use gpui_kit::component::{
    IndexPath,
    select::{Select, SelectEvent, SelectState},
};
use itinavis_local::transport::{
    self, CharSize, Endpoint, FlowControl, LineEnding, Parity, Profile, Protocol, Serial, StopBits,
    Terminal,
};
use itinavis_plugins::{Plugin, require};
use local::{Choices, OptionName};

const TLS: &str = "Telnet/TLS";
const TELNET: &str = "Telnet";
const RAW: &str = "Raw TCP";
const SERIAL: &str = "Serial";
const PIPE: &str = if cfg!(windows) {
    "Named pipe"
} else {
    "Unix socket"
};

const PROTOCOLS: [(&str, Plugin); 5] = [
    (TLS, Plugin::Telnet),
    (TELNET, Plugin::Telnet),
    (RAW, Plugin::Raw),
    (SERIAL, Plugin::Serial),
    (PIPE, Plugin::Raw),
];

fn protocols(has: impl Fn(Plugin) -> bool) -> Vec<&'static str> {
    PROTOCOLS
        .into_iter()
        .filter_map(|(name, provider)| has(provider).then_some(name))
        .collect()
}

fn offers_stream(plugin: Plugin) -> bool {
    itinavis_plugins::menu_action(plugin, "Stream")
}

fn default_port(protocol: Option<&str>) -> &'static str {
    match protocol {
        Some(TLS) => "992",
        Some(TELNET) => "23",
        _ => "",
    }
}

struct Form {
    protocol: Choices,
    host: Entity<InputState>,
    port: Entity<InputState>,
    pipe: Entity<InputState>,
    device: Choices,
    speed: Entity<InputState>,
    bits: Choices,
    parity: Choices,
    stop: Choices,
    flow: Choices,
    emulation: Choices,
    ending: Choices,
    error: Option<String>,
}

impl Form {
    fn new(ports: Vec<PathBuf>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut choices = |items: Vec<&str>| {
            let selected = (!items.is_empty()).then_some(IndexPath::new(0));
            let items = items
                .into_iter()
                .map(|s| OptionName(s.into()))
                .collect::<Vec<_>>();
            cx.new(|cx| SelectState::new(items, selected, win, cx))
        };
        let names = protocols(offers_stream);
        let port = default_port(names.first().copied());
        let protocol = choices(names);
        let device = choices(ports.iter().filter_map(|p| p.to_str()).collect());
        let bits = choices(vec!["8", "7", "6", "5"]);
        let parity = choices(vec!["N", "E", "O"]);
        let stop = choices(vec!["1", "2"]);
        let flow = choices(vec!["-", "RTS/CTS", "XON/XOFF"]);
        let emulation = choices(Emulation::ALL.into_iter().map(Emulation::term).collect());
        let ending = choices(vec!["CR+LF", "CR", "LF"]);
        cx.subscribe_in(
            &protocol,
            win,
            |form, state, _: &SelectEvent<_>, win, cx| {
                let port = default_port(state.read(cx).selected_value().map(String::as_str));
                form.port
                    .update(cx, |field, cx| field.set_value(port, win, cx));
                form.error = None;
                cx.notify();
            },
        )
        .detach();
        Self {
            protocol,
            device,
            bits,
            parity,
            stop,
            flow,
            emulation,
            ending,
            host: cx.new(|cx| InputState::new(win, cx)),
            port: cx.new(|cx| InputState::new(win, cx).default_value(port)),
            pipe: cx.new(|cx| {
                InputState::new(win, cx).default_value(if cfg!(windows) {
                    r"\\.\pipe\"
                } else {
                    "/"
                })
            }),
            speed: cx.new(|cx| InputState::new(win, cx).default_value("115200")),
            error: None,
        }
    }

    fn profile(&self, cx: &App) -> Option<Profile> {
        let selected = |e: &Choices| e.read(cx).selected_value().cloned();
        let kind = selected(&self.protocol)?;
        let endpoint = match kind.as_str() {
            SERIAL => Endpoint::Serial(Serial {
                device: selected(&self.device)?.into(),
                baud: self
                    .speed
                    .read(cx)
                    .value()
                    .parse::<u32>()
                    .ok()
                    .filter(|v| *v > 0)?,
                bits: match selected(&self.bits)?.as_str() {
                    "5" => CharSize::Bits5,
                    "6" => CharSize::Bits6,
                    "7" => CharSize::Bits7,
                    _ => CharSize::Bits8,
                },
                parity: match selected(&self.parity)?.as_str() {
                    "E" => Parity::Even,
                    "O" => Parity::Odd,
                    _ => Parity::None,
                },
                stop: if selected(&self.stop)? == "2" {
                    StopBits::Two
                } else {
                    StopBits::One
                },
                flow: match selected(&self.flow)?.as_str() {
                    "RTS/CTS" => FlowControl::RtsCts,
                    "XON/XOFF" => FlowControl::XonXoff,
                    _ => FlowControl::None,
                },
            }),
            PIPE => Endpoint::Pipe(self.pipe.read(cx).value().as_str().into()),
            kind => {
                let host = self.host.read(cx).value().trim().to_owned();
                if host.is_empty()
                    || host.contains(['@', '/', '\\'])
                    || host.chars().any(char::is_whitespace)
                {
                    return None;
                }
                let port = self
                    .port
                    .read(cx)
                    .value()
                    .parse::<u16>()
                    .ok()
                    .filter(|v| *v > 0)?;
                let protocol = match kind {
                    TLS => Protocol::TelnetTls,
                    TELNET => Protocol::Telnet,
                    RAW => Protocol::Raw,
                    _ => return None,
                };
                Endpoint::Tcp {
                    protocol,
                    host,
                    port,
                }
            }
        };
        let term = selected(&self.emulation)?;
        let emulation = Emulation::ALL.into_iter().find(|e| e.term() == term)?;
        let line_ending = match selected(&self.ending)?.as_str() {
            "LF" => LineEnding::Lf,
            "CR" => LineEnding::Cr,
            _ => LineEnding::CrLf,
        };
        Some(Profile {
            endpoint,
            emulation,
            line_ending,
        })
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = |key: &'static str, field: AnyElement| {
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().w(rems(11.)).flex_shrink_0().child(label(key)))
                .child(div().min_w_0().flex_1().child(field))
        };
        let choice = |key: &'static str, state: &Choices| {
            row(
                key,
                Select::new(state)
                    .id(key)
                    .small()
                    .accessibility_label(label(key))
                    .into_any_element(),
            )
        };
        let input = |key: &'static str, state: &Entity<InputState>| {
            row(
                key,
                Input::new(state)
                    .id(key)
                    .small()
                    .aria_label(label(key))
                    .into_any_element(),
            )
        };
        let kind = self
            .protocol
            .read(cx)
            .selected_value()
            .map(String::as_str)
            .unwrap_or(TLS);
        let mut content = div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(choice("stream_protocol", &self.protocol));
        content = match kind {
            SERIAL => content
                .child(choice("stream_device", &self.device))
                .when(self.device.read(cx).selected_value().is_none(), |d| {
                    d.child(label("stream_no_devices"))
                })
                .child(input("stream_speed", &self.speed))
                .child(choice("stream_bits", &self.bits))
                .child(choice("stream_parity", &self.parity))
                .child(choice("stream_stop", &self.stop))
                .child(choice("stream_flow", &self.flow)),
            PIPE => content.child(input("stream_pipe", &self.pipe)),
            _ => content
                .child(input("stream_host", &self.host))
                .child(input("stream_port", &self.port))
                .when(kind != TLS, |d| {
                    d.child(
                        div()
                            .text_color(cx.theme().danger)
                            .child(label("stream_plaintext")),
                    )
                }),
        };
        content
            .child(choice("terminal_emulation", &self.emulation))
            .child(choice("stream_ending", &self.ending))
            .when_some(self.error.clone(), |d, msg| {
                d.child(div().text_color(cx.theme().danger).child(msg))
            })
    }
}

impl Shell {
    pub(crate) fn stream_provider(protocol: &str) -> Option<Plugin> {
        PROTOCOLS
            .into_iter()
            .find_map(|(name, provider)| (name == protocol).then_some(provider))
    }

    fn stream_kind(&self) -> Option<(&'static str, Option<&PathBuf>)> {
        Some(match &self.stream.as_ref()?.endpoint {
            Endpoint::Tcp { protocol, .. } => (
                match protocol {
                    Protocol::TelnetTls => TLS,
                    Protocol::Telnet => TELNET,
                    Protocol::Raw => RAW,
                },
                None,
            ),
            Endpoint::Serial(settings) => (SERIAL, Some(&settings.device)),
            Endpoint::Pipe(_) => (PIPE, None),
        })
    }

    pub(crate) fn stream_tag(protocol: &str) -> &'static str {
        match protocol {
            TLS => "TELNET/S",
            TELNET => "TELNET",
            RAW => "TCP",
            SERIAL => "SERIAL",
            PIPE if cfg!(windows) => "PIPE",
            PIPE => "UNIX",
            _ => "STREAM",
        }
    }

    pub(crate) fn stream_protocol(&self) -> Option<&'static str> {
        self.stream_kind().map(|(name, _)| Self::stream_tag(name))
    }

    pub(super) fn stream_resume(&self) -> Option<tabs::Resume> {
        let (protocol, device) = self.stream_kind()?;
        Some(tabs::Resume::Stream {
            protocol: protocol.to_owned(),
            device: device.cloned(),
            missing: false,
        })
    }
}

impl Workspace {
    pub(crate) fn stream_dialog(&self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        self.stream_dialog_at(id, None, win, cx);
    }

    pub(crate) fn stream_dialog_at(
        &self,
        id: PaneId,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !menus::Item::Stream.available() {
            return;
        }
        let empty = self.files.is_empty().then_some(self.next_id);
        let ports = cx.background_spawn(async {
            if offers_stream(Plugin::Serial) {
                transport::ports().unwrap_or_default()
            } else {
                Vec::new()
            }
        });
        cx.spawn_in(win, async move |owner, cx| {
            let ports = ports.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                if empty.map_or_else(
                    || !w.files.contains_key(&id),
                    |next| !w.files.is_empty() || w.next_id != next,
                ) {
                    return;
                }
                let form = cx.new(|cx| Form::new(ports, win, cx));
                if let Some(tabs::Resume::Stream {
                    protocol, device, ..
                }) = w
                    .files
                    .get(&id)
                    .filter(|s| s.resumes_terminal(split))
                    .and_then(|s| s.resume.as_ref())
                {
                    form.update(cx, |f, cx| {
                        f.protocol
                            .update(cx, |field, cx| field.set_selected_value(protocol, win, cx));
                        f.port.update(cx, |field, cx| {
                            field.set_value(default_port(Some(protocol)), win, cx)
                        });
                        if let Some(device) = device {
                            f.device.update(cx, |field, cx| {
                                field.set_selected_value(&device.display().to_string(), win, cx)
                            });
                        }
                    });
                }
                let owner = cx.weak_entity();
                win.open_alert_dialog(cx, move |d, win, _| {
                    let owner = owner.clone();
                    let form = form.clone();
                    d.confirm()
                        .width(win.rem_size() * 34.)
                        .title(label("stream_session"))
                        .button_props(commands::buttons("start"))
                        .child(form.clone())
                        .on_ok(move |_, win, cx| {
                            let Some(profile) = form.read(cx).profile(cx) else {
                                form.update(cx, |s, cx| {
                                    s.error = Some(label("stream_invalid"));
                                    cx.notify();
                                });
                                return false;
                            };
                            let _ = owner
                                .update(cx, |w, cx| w.open_stream(id, profile, split, win, cx));
                            true
                        })
                });
            });
        })
        .detach();
    }

    pub(super) fn open_stream(
        &self,
        id: PaneId,
        profile: Profile,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = self.files.get(&id);
        if slot.is_none() && !self.files.is_empty() {
            return;
        }
        let anchor = slot.map(|s| s.pane.entity_id());
        let empty_id = self.next_id;
        let resuming = slot.is_some_and(|s| s.resumes_terminal(split));
        if let Some(slot) = slot.filter(|_| resuming) {
            slot.set_resume_state(Some(tabs::TabState::Connecting), cx);
        }
        let title = match &profile.endpoint {
            Endpoint::Tcp {
                protocol,
                host,
                port,
            } => {
                let name = match protocol {
                    Protocol::TelnetTls => TLS,
                    Protocol::Telnet => TELNET,
                    Protocol::Raw => RAW,
                };
                format!("{name} · {host}:{port}")
            }
            Endpoint::Pipe(path) => format!("{PIPE} · {}", path.display()),
            Endpoint::Serial(settings) => {
                format!("{} · {}", settings.device.display(), settings.baud)
            }
        };
        let job = cx.background_spawn(async move {
            require(match &profile.endpoint {
                Endpoint::Serial(_) => Plugin::Serial,
                Endpoint::Pipe(_)
                | Endpoint::Tcp {
                    protocol: Protocol::Raw,
                    ..
                } => Plugin::Raw,
                Endpoint::Tcp { .. } => Plugin::Telnet,
            })?;
            Terminal::open(profile.clone()).map(|t| (t, profile))
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                if w.files.get(&id).map(|s| s.pane.entity_id()) != anchor
                    || (anchor.is_none() && (!w.files.is_empty() || w.next_id != empty_id))
                {
                    return;
                }
                if resuming {
                    w.files[&id].set_resume_state(None, cx);
                }
                match result {
                    Ok((terminal, profile)) => {
                        let parent = cx.weak_entity();
                        let shell = cx.new(|cx| {
                            let mut shell = Shell::new(terminal, title, parent, cx);
                            shell.stream = Some(profile);
                            shell.scheme = w.settings.scheme;
                            shell
                        });
                        if resuming && w.files[&id].connection_lost(cx) {
                            w.files.get_mut(&id).unwrap().shell = Some(shell);
                            if id == w.active {
                                w.focus_command(win, cx);
                            }
                            cx.notify();
                        } else if anchor.is_none() {
                            // Allocate the first tab only after the user has
                            // confirmed and a connection has actually opened.
                            w.first_tab(remote::channels::terminal_location(), win, cx);
                            let slot = w.files.get_mut(&w.active).unwrap();
                            slot.terminal_tab = true;
                            slot.shell = Some(shell);
                            w.focus_command(win, cx);
                            cx.notify();
                        } else {
                            w.add_terminal_tab(id, shell, split, win, cx);
                        }
                        transfer::signal(w.settings.transfer.sound_connected);
                    }
                    Err(error) => {
                        transfer::signal(w.settings.transfer.sound_disconnect);
                        w.notice = Some(format!("{title} · {error}"));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod plugin_tests {
    use super::{PIPE, Plugin, RAW, SERIAL, TELNET, TLS, default_port, protocols};
    #[test]
    fn stream_choices_follow_available_transports_and_their_own_default_ports() {
        assert!(protocols(|_| false).is_empty());
        for (plugin, expected, port) in [
            (Plugin::Telnet, vec![TLS, TELNET], "992"),
            (Plugin::Raw, vec![RAW, PIPE], ""),
            (Plugin::Serial, vec![SERIAL], ""),
        ] {
            let names = protocols(|p| p == plugin);
            assert_eq!(names, expected);
            assert_eq!(default_port(names.first().copied()), port);
        }
        assert_eq!(default_port(Some(TELNET)), "23");
    }
}
