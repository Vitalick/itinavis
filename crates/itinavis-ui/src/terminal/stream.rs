use super::*;
use gpui_kit::component::{
    IndexPath,
    select::{SelectEvent, SelectState},
};
use itinavis_local::transport::{
    self, CharSize, Endpoint, FlowControl, LineEnding, PIPE_NAME as PIPE, PIPE_PREFIX, PIPE_TAG,
    Parity, Profile, Protocol, Serial, StopBits, Terminal,
};
use itinavis_plugins::{Plugin, require};
use local::{Choices, OptionName};

const TLS: &str = "Telnet/TLS";
const TELNET: &str = "Telnet";
const RAW: &str = "Raw TCP";
const SERIAL: &str = "Serial";

#[derive(Clone, Copy)]
pub(crate) enum StreamTarget {
    New(Option<SplitAxis>),
    QuickConnect(EntityId, Option<SplitAxis>),
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamKind {
    Tcp(Protocol),
    Serial,
    Pipe,
}

impl StreamKind {
    pub(crate) const ALL: [Self; 5] = [
        Self::Tcp(Protocol::TelnetTls),
        Self::Tcp(Protocol::Telnet),
        Self::Tcp(Protocol::Raw),
        Self::Serial,
        Self::Pipe,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Tcp(Protocol::TelnetTls) => TLS,
            Self::Tcp(Protocol::Telnet) => TELNET,
            Self::Tcp(Protocol::Raw) => RAW,
            Self::Serial => SERIAL,
            Self::Pipe => PIPE,
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    pub(crate) fn provider(self) -> Plugin {
        match self {
            Self::Tcp(Protocol::Raw) | Self::Pipe => Plugin::Raw,
            Self::Tcp(_) => Plugin::Telnet,
            Self::Serial => Plugin::Serial,
        }
    }

    pub(crate) fn port(self) -> u16 {
        match self {
            Self::Tcp(Protocol::TelnetTls) => 992,
            Self::Tcp(Protocol::Telnet) => 23,
            _ => 0,
        }
    }
}

fn protocols(has: impl Fn(Plugin) -> bool) -> Vec<&'static str> {
    StreamKind::ALL
        .into_iter()
        .filter_map(|kind| has(kind.provider()).then_some(kind.name()))
        .collect()
}

fn offers_stream(plugin: Plugin) -> bool {
    itinavis_plugins::menu_action(plugin, "Stream")
}

fn default_port(protocol: Option<&str>) -> String {
    match protocol.and_then(StreamKind::named).map(StreamKind::port) {
        None | Some(0) => String::new(),
        Some(port) => port.to_string(),
    }
}

struct StreamForm {
    protocol: Choices,
    host: Entity<InputState>,
    port: Entity<InputState>,
    fields: StreamFields,
    error: Option<String>,
}

/// Endpoint-specific controls and terminal options shared by both connection forms.
pub(crate) struct StreamFields {
    pipe: Entity<InputState>,
    device: Choices,
    speed: Entity<InputState>,
    bits: Choices,
    parity: Choices,
    stop: Choices,
    flow: Choices,
    emulation: Choices,
    ending: Choices,
}

fn choices(items: Vec<&str>, win: &mut Window, cx: &mut App) -> Choices {
    let selected = (!items.is_empty()).then_some(IndexPath::new(0));
    let items = items
        .into_iter()
        .map(|s| OptionName(s.into()))
        .collect::<Vec<_>>();
    cx.new(|cx| SelectState::new(items, selected, win, cx))
}

impl StreamForm {
    fn new(ports: Vec<PathBuf>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let names = protocols(offers_stream);
        let port = default_port(names.first().copied());
        let protocol = choices(names, win, cx);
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
            host: cx.new(|cx| InputState::new(win, cx)),
            port: cx.new(|cx| InputState::new(win, cx).default_value(port)),
            fields: StreamFields::new(ports, win, cx),
            error: None,
        }
    }

    fn profile(&self, cx: &App) -> Option<Profile> {
        let kind = StreamKind::named(self.protocol.read(cx).selected_value()?)?;
        self.fields.profile(kind, &self.host, &self.port, cx)
    }
}

impl StreamFields {
    pub(crate) fn for_connection<T: 'static>(win: &mut Window, cx: &mut Context<T>) -> Self {
        let fields = Self::new(Vec::new(), win, cx);
        if offers_stream(Plugin::Serial) {
            let device = fields.device.clone();
            let ports = cx.background_spawn(async { transport::ports().unwrap_or_default() });
            cx.spawn_in(win, async move |owner, cx| {
                let ports = ports.await;
                let _ = owner.update_in(cx, |_, win, cx| {
                    let items = ports
                        .iter()
                        .filter_map(|p| p.to_str())
                        .map(|s| OptionName(s.into()))
                        .collect::<Vec<_>>();
                    let selected = (!items.is_empty()).then_some(IndexPath::new(0));
                    device.update(cx, |field, cx| {
                        field.set_items(items, win, cx);
                        field.set_selected_index(selected, win, cx);
                    });
                    cx.notify();
                });
            })
            .detach();
        }
        fields
    }

    fn new(ports: Vec<PathBuf>, win: &mut Window, cx: &mut App) -> Self {
        Self {
            device: choices(ports.iter().filter_map(|p| p.to_str()).collect(), win, cx),
            bits: choices(vec!["8", "7", "6", "5"], win, cx),
            parity: choices(vec!["N", "E", "O"], win, cx),
            stop: choices(vec!["1", "2"], win, cx),
            flow: choices(vec!["-", "RTS/CTS", "XON/XOFF"], win, cx),
            emulation: choices(
                Emulation::ALL.into_iter().map(Emulation::term).collect(),
                win,
                cx,
            ),
            ending: choices(vec!["CR+LF", "CR", "LF"], win, cx),
            pipe: cx.new(|cx| InputState::new(win, cx).default_value(PIPE_PREFIX)),
            speed: cx.new(|cx| InputState::new(win, cx).default_value("115200")),
        }
    }

    pub(crate) fn profile(
        &self,
        kind: StreamKind,
        host: &Entity<InputState>,
        port: &Entity<InputState>,
        cx: &App,
    ) -> Option<Profile> {
        let selected = |e: &Choices| e.read(cx).selected_value().cloned();
        let endpoint = match kind {
            StreamKind::Serial => Endpoint::Serial(Serial {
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
            StreamKind::Pipe => {
                let path = self.pipe.read(cx).value();
                if path == PIPE_PREFIX || !Path::new(path.as_str()).is_absolute() {
                    return None;
                }
                Endpoint::Pipe(path.as_str().into())
            }
            StreamKind::Tcp(protocol) => {
                let host = host.read(cx).value().trim().to_owned();
                if host.is_empty()
                    || host.contains(['@', '/', '\\'])
                    || host.chars().any(char::is_whitespace)
                {
                    return None;
                }
                let port = port
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|v| *v > 0)?;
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

fn row(key: &'static str, field: impl IntoElement) -> Div {
    div()
        .flex()
        .gap_2()
        .items_center()
        .child(div().w(rems(11.)).flex_shrink_0().child(label(key)))
        .child(div().min_w_0().flex_1().child(field))
}

fn choice(key: &'static str, state: &Choices) -> Div {
    row(
        key,
        itinavis_ui_components::ChoiceField::new(state, key, label(key)),
    )
}

fn input(key: &'static str, state: &Entity<InputState>) -> Div {
    row(
        key,
        Input::new(state).id(key).small().aria_label(label(key)),
    )
}

impl StreamFields {
    pub(crate) fn render_stream_fields(&self, kind: StreamKind, cx: &App) -> Div {
        let content = div().flex().flex_col().gap_2();
        let content = match kind {
            StreamKind::Serial => content
                .child(choice("stream.device", &self.device))
                .when(self.device.read(cx).selected_value().is_none(), |d| {
                    d.child(label("stream.no_devices"))
                })
                .child(input("stream.speed", &self.speed))
                .child(choice("stream.bits", &self.bits))
                .child(choice("stream.parity", &self.parity))
                .child(choice("stream.stop", &self.stop))
                .child(choice("stream.flow", &self.flow)),
            StreamKind::Pipe => content.child(input("stream.pipe", &self.pipe)),
            StreamKind::Tcp(_) => content,
        };
        content
            .child(choice("terminal.emulation", &self.emulation))
            .child(choice("stream.ending", &self.ending))
    }
}

impl Render for StreamForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = self
            .protocol
            .read(cx)
            .selected_value()
            .and_then(|s| StreamKind::named(s))
            .unwrap_or(StreamKind::Tcp(Protocol::TelnetTls));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(choice("stream.protocol", &self.protocol))
            .when(matches!(kind, StreamKind::Tcp(_)), |content| {
                content
                    .child(input("stream.host", &self.host))
                    .child(input("stream.port", &self.port))
                    .when(kind != StreamKind::Tcp(Protocol::TelnetTls), |d| {
                        d.child(
                            div()
                                .text_color(cx.theme().danger)
                                .child(label("stream.plaintext")),
                        )
                    })
            })
            .child(self.fields.render_stream_fields(kind, cx))
            .when_some(self.error.clone(), |d, msg| {
                d.child(div().text_color(cx.theme().danger).child(msg))
            })
    }
}

impl Shell {
    pub(crate) fn stream_provider(protocol: &str) -> Option<Plugin> {
        StreamKind::named(protocol).map(StreamKind::provider)
    }

    fn stream_kind(&self) -> Option<(&'static str, Option<&PathBuf>)> {
        Some(match &self.stream.as_ref()?.endpoint {
            Endpoint::Tcp { protocol, .. } => (StreamKind::Tcp(*protocol).name(), None),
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
            PIPE => PIPE_TAG,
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
                let form = cx.new(|cx| StreamForm::new(ports, win, cx));
                let target = if let Some(tabs::Resume::Stream {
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
                            f.fields.device.update(cx, |field, cx| {
                                field.set_selected_value(&device.display().to_string(), win, cx)
                            });
                        }
                    });
                    StreamTarget::Resume
                } else {
                    StreamTarget::New(split)
                };
                let owner = cx.weak_entity();
                win.open_alert_dialog(cx, move |d, win, _| {
                    let owner = owner.clone();
                    let form = form.clone();
                    d.confirm()
                        .width(win.rem_size() * 34.)
                        .title(label("stream.session"))
                        .footer(commands::buttons("common.start"))
                        .child(form.clone())
                        .on_ok(move |_, win, cx| {
                            let Some(profile) = form.read(cx).profile(cx) else {
                                form.update(cx, |s, cx| {
                                    s.error = Some(label("stream.invalid"));
                                    cx.notify();
                                });
                                return false;
                            };
                            let _ = owner
                                .update(cx, |w, cx| w.open_stream(id, profile, target, win, cx));
                            true
                        })
                });
            });
        })
        .detach();
    }

    pub(crate) fn open_stream(
        &self,
        id: PaneId,
        profile: Profile,
        target: StreamTarget,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = self.files.get(&id);
        if slot.is_none() && !self.files.is_empty() {
            return;
        }
        let anchor = slot.map(|s| s.pane.entity_id());
        let empty_id = self.next_id;
        if matches!(target, StreamTarget::Resume) {
            let Some(slot) = slot.filter(|s| s.resumes_terminal(None)) else {
                return;
            };
            slot.set_resume_state(Some(tabs::TabState::Connecting), cx);
        }
        let title = match &profile.endpoint {
            Endpoint::Tcp {
                protocol,
                host,
                port,
            } => {
                let name = StreamKind::Tcp(*protocol).name();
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
                if let StreamTarget::QuickConnect(request, _) = target {
                    // Keep the original diagnostics for TCP and TLS failures
                    // after lookup, including certificate validation errors.
                    let error = result
                        .as_ref()
                        .is_err_and(transport::is_resolution_error)
                        .then_some("ssh.error.dns");
                    if !w.finish_quick_connect(request, error, win, cx) {
                        return;
                    }
                }
                if w.files.get(&id).map(|s| s.pane.entity_id()) != anchor
                    || (anchor.is_none() && (!w.files.is_empty() || w.next_id != empty_id))
                {
                    return;
                }
                if matches!(target, StreamTarget::Resume) {
                    w.files[&id].set_resume_state(None, cx);
                }
                match result {
                    Ok((terminal, profile)) => {
                        let parent = cx.weak_entity();
                        let shell = cx.new(|cx| {
                            let mut shell = Shell::new(terminal, title, parent, cx);
                            shell.stream = Some(profile);
                            shell.configure_new_terminal(&w.settings, cx);
                            shell
                        });
                        if matches!(target, StreamTarget::Resume) {
                            w.resume_terminal_tab(id, shell, win, cx);
                        } else if anchor.is_none() {
                            // Allocate the first tab only after the user has
                            // confirmed and a connection has actually opened.
                            w.first_tab(remote::channels::terminal_location(), win, cx);
                            let slot = w.files.get_mut(&w.active).unwrap();
                            slot.terminal_tab = true;
                            slot.shell = Some(shell);
                            w.focus_command(win, cx);
                            cx.notify();
                        } else if let StreamTarget::New(split)
                        | StreamTarget::QuickConnect(_, split) = target
                        {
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

    #[gpui_kit::test]
    fn stream_fields_build_serial_pipe_and_tcp_profiles_without_opening_them(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use super::{
            Emulation, Endpoint, InputState, LineEnding, PIPE_PREFIX, Protocol, StreamFields,
            StreamKind,
        };
        use gpui_kit::AppContext;
        cx.update(gpui_kit::init);
        cx.add_empty_window().update(|win, cx| {
            let fields = StreamFields::new(vec!["device".into()], win, cx);
            let host = cx.new(|cx| InputState::new(win, cx).default_value("vm.test"));
            let port = cx.new(|cx| InputState::new(win, cx).default_value("2020"));
            for (field, value) in [(&fields.emulation, "vt100"), (&fields.ending, "LF")] {
                field.update(cx, |f, cx| f.set_selected_value(&value.to_owned(), win, cx));
            }
            fields
                .speed
                .update(cx, |f, cx| f.set_value("9600", win, cx));
            let pipe = format!("{PIPE_PREFIX}test");
            fields
                .pipe
                .update(cx, |f, cx| f.set_value(pipe.clone(), win, cx));
            for kind in StreamKind::ALL {
                let profile = fields.profile(kind, &host, &port, cx).unwrap();
                assert_eq!(profile.emulation, Emulation::Vt100);
                assert_eq!(profile.line_ending, LineEnding::Lf);
                match profile.endpoint {
                    Endpoint::Serial(settings) => {
                        assert_eq!(kind, StreamKind::Serial);
                        assert_eq!(settings.device.to_str(), Some("device"));
                        assert_eq!(settings.baud, 9600);
                    }
                    Endpoint::Pipe(path) => {
                        assert_eq!(kind, StreamKind::Pipe);
                        assert_eq!(path.to_str(), Some(pipe.as_str()));
                    }
                    Endpoint::Tcp {
                        protocol,
                        host,
                        port,
                    } => {
                        assert_eq!(kind, StreamKind::Tcp(protocol));
                        assert_eq!(host, "vm.test");
                        assert_eq!(port, 2020);
                    }
                }
            }
            port.update(cx, |f, cx| f.set_value("0", win, cx));
            assert!(
                fields
                    .profile(StreamKind::Tcp(Protocol::Raw), &host, &port, cx)
                    .is_none()
            );
        });
    }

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
