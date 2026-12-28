//! Quick connect is shared by the toolbar, new tab menu and server sidebar.
use super::*;
use crate::terminal::{StreamFields, StreamKind, StreamTarget};
use access::{Account, Method};
use gpui_kit::component::Icon;
use itinavis_local::transport::{Endpoint, LineEnding, Profile as Stream, Protocol};
mod form;

const HOST_EXAMPLE: &str = "user@host:22";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ssh(Mode),
    Stream(StreamKind),
}

impl Kind {
    fn all() -> impl Iterator<Item = Self> {
        [Mode::Terminal, Mode::Files, Mode::Both]
            .into_iter()
            .map(Self::Ssh)
            .chain(StreamKind::ALL.into_iter().map(Self::Stream))
    }

    fn title(self) -> String {
        match self {
            Self::Ssh(Mode::Terminal) => "SSH".into(),
            Self::Ssh(Mode::Files) => "SFTP".into(),
            Self::Ssh(Mode::Both) => label("ssh.quick.both"),
            Self::Stream(kind) => kind.name().into(),
        }
    }

    fn port(self) -> u16 {
        match self {
            Self::Ssh(_) => 22,
            Self::Stream(kind) => kind.port(),
        }
    }

    fn available(self) -> bool {
        match self {
            Self::Ssh(mode) => SshChannels::current().resolve(Some(mode)) == Some(mode),
            Self::Stream(kind) => enabled(kind.provider()),
        }
    }

    fn uses_host(self) -> bool {
        matches!(self, Self::Ssh(_) | Self::Stream(StreamKind::Tcp(_)))
    }
}

struct Address {
    host: String,
    user: String,
    port: u16,
    kind: Kind,
}
fn parse_address(raw: &str) -> Result<Address, &'static str> {
    const INVALID: &str = "ssh.quick.invalid";
    let raw = raw.trim();
    let (kind, raw) = match raw.split_once("://") {
        None => (Kind::Ssh(Mode::Terminal), raw),
        Some((scheme, host)) => (
            match scheme.to_ascii_lowercase().as_str() {
                "ssh" => Kind::Ssh(Mode::Terminal),
                "sftp" => Kind::Ssh(Mode::Files),
                "telnet" => Kind::Stream(StreamKind::Tcp(Protocol::Telnet)),
                "telnets" => Kind::Stream(StreamKind::Tcp(Protocol::TelnetTls)),
                "tcp" => Kind::Stream(StreamKind::Tcp(Protocol::Raw)),
                _ => return Err(INVALID),
            },
            host,
        ),
    };
    let (user, host) = raw.split_once('@').unwrap_or(("", raw));
    if user.contains([':', '/', '\\', '?', '#'])
        || raw.contains(char::is_whitespace)
        || host.contains('@')
        || (raw.contains('@') && (user.is_empty() || !matches!(kind, Kind::Ssh(_))))
    {
        return Err(INVALID);
    }
    let (host, port) = if let Some(rest) = host.strip_prefix('[') {
        let (ip, end) = rest.split_once(']').ok_or(INVALID)?;
        ip.parse::<std::net::Ipv6Addr>().map_err(|_| INVALID)?;
        (
            ip,
            if end.is_empty() {
                None
            } else {
                Some(end.strip_prefix(':').ok_or(INVALID)?)
            },
        )
    } else if host.parse::<std::net::Ipv6Addr>().is_ok() {
        (host, None)
    } else {
        host.split_once(':')
            .map_or((host, None), |(host, p)| (host, Some(p)))
    };
    let port = if let Some(port) = port {
        port.parse()
            .ok()
            .filter(|p: &u16| *p > 0 && port.bytes().all(|c| c.is_ascii_digit()))
            .ok_or("ssh.profile.invalid_port")?
    } else {
        kind.port()
    };
    if !itinavis_ssh::valid_host(host) {
        return Err(INVALID);
    }
    Ok(Address {
        host: host.to_owned(),
        user: user.to_owned(),
        port,
        kind,
    })
}

pub(super) fn parse_ssh_address(raw: &str) -> Result<(Mode, String, String, u16), &'static str> {
    let address = parse_address(raw)?;
    let Kind::Ssh(mode) = address.kind else {
        return Err("ssh.quick.invalid");
    };
    Ok((mode, address.host, address.user, address.port))
}

fn ssh_profile(
    host: String,
    port: u16,
    mode: Mode,
    user: String,
    key: String,
    method: Method,
) -> Result<catalog::Profile, &'static str> {
    let user = if user.is_empty() {
        profiles::system_user()
    } else {
        user
    };
    validate_ssh_defaults(&user, &key)?;
    let profile = catalog::Profile {
        storage: None,
        id: 0,
        name: String::new(),
        group: String::new(),
        favorite: false,
        host,
        port,
        user,
        private_key: key,
        agent: method.source(),
        prefs: Preferences {
            mode: Some(mode),
            ..Default::default()
        },
    };
    profile.validate()?;
    Ok(profile)
}

struct ConnectionForm {
    anchor: PaneId,
    split: Option<SplitAxis>,
    kind: Kind,
    host: Entity<InputState>,
    user: Entity<InputState>,
    port: Entity<InputState>,
    stream: Option<StreamFields>,
    key: Entity<InputState>,
    accounts: Vec<Account>,
    account: Option<usize>,
    method: Method,
    gateway: Option<std::sync::Weak<Live>>,
    via: bool,
    save: bool,
    tab: bool,
    startup: bool,
    error: Option<&'static str>,
}

struct QuickConnectDialog {
    input: Entity<InputState>,
    error: Option<&'static str>,
}

fn address_error(id: &'static str, key: &'static str, cx: &App) -> impl IntoElement {
    let message = label(key);
    div()
        .id(id)
        .role(Role::Alert)
        .test_support()
        .aria_label(message.clone())
        .text_sm()
        .text_color(cx.theme().danger)
        .child(message)
}

impl Render for QuickConnectDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                Input::new(&self.input)
                    .id("enter-host-dialog")
                    .aria_label(label("ssh.quick.enter"))
                    .cleanable(true),
            )
            .when_some(self.error, |d, key| {
                d.child(address_error("quick-dialog-error", key, cx))
            })
    }
}

fn defer_stream(
    anchor: PaneId,
    split: Option<SplitAxis>,
    profile: Stream,
    win: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let owner = cx.weak_entity();
    win.defer(cx, move |win, cx| {
        let _ = owner.update(cx, |w, cx| {
            if w.files.is_empty() {
                win.focus(&w.focus, cx);
            }
            w.open_stream(anchor, profile, StreamTarget::New(split), win, cx)
        });
    });
}

impl Workspace {
    pub(crate) fn enter_host_input(win: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(HOST_EXAMPLE));
        cx.subscribe_in(&input, win, |w, _, event, win, cx| match event {
            InputEvent::PressEnter { .. } => w.quick_connect_from_home(win, cx),
            InputEvent::Change if w.enter_host_error.take().is_some() => cx.notify(),
            _ => {}
        })
        .detach();
        input
    }

    pub(crate) fn connect_from_home(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let address = self.enter_host.read(cx).value().trim().to_owned();
        self.connection_form_at(self.active, None, &address, win, cx);
    }

    fn quick_connect_from_home(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let address = self.enter_host.read(cx).value();
        if let Err(key) = self.quick_connect_at(self.active, None, &address, win, cx) {
            self.enter_host_error = Some(key);
            self.enter_host.update(cx, |input, cx| input.focus(win, cx));
            cx.notify();
            return;
        }
        self.enter_host
            .update(cx, |input, cx| input.set_value("", win, cx));
    }

    fn quick_connect_at(
        &mut self,
        anchor: PaneId,
        split: Option<SplitAxis>,
        address: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        // Validate before closing the compact dialog or clearing the home input.
        let Address {
            host,
            user,
            port,
            kind,
        } = parse_address(address)?;
        if !kind.available() {
            return Err("plugins.unavailable");
        }
        if port == 0 {
            return Err("ssh.profile.invalid_port");
        }
        let owner = cx.weak_entity();
        match kind {
            Kind::Ssh(mode) => {
                let profile = ssh_profile(host, port, mode, user, String::new(), Method::Auto)?;
                let mut request =
                    Request::from_profile(&profile, &catalog::Catalog::default(), anchor);
                if let Some(axis) = split {
                    request.target = Destination::Split(axis);
                }
                win.defer(cx, move |win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        if w.files.is_empty() {
                            win.focus(&w.focus, cx);
                        }
                        w.queue_connections(vec![request], win, cx)
                    });
                });
            }
            Kind::Stream(StreamKind::Tcp(protocol)) => {
                let profile = Stream {
                    endpoint: Endpoint::Tcp {
                        protocol,
                        host,
                        port,
                    },
                    emulation: Emulation::default(),
                    line_ending: LineEnding::CrLf,
                };
                defer_stream(anchor, split, profile, win, cx);
            }
            Kind::Stream(_) => return Err("ssh.quick.invalid"),
        }
        Ok(())
    }

    pub(crate) fn enter_host_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.enter_host_at(self.active, None, win, cx);
    }

    pub(crate) fn enter_host_at(
        &mut self,
        anchor: PaneId,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(HOST_EXAMPLE));
        let form = cx.new(|cx: &mut Context<QuickConnectDialog>| {
            cx.subscribe(&input, |form, _, event, cx| {
                if matches!(event, InputEvent::Change) && form.error.take().is_some() {
                    cx.notify();
                }
            })
            .detach();
            QuickConnectDialog {
                input: input.clone(),
                error: None,
            }
        });
        let owner = cx.weak_entity();
        win.open_dialog(cx, move |dialog, _, _| {
            let form = form.clone();
            let owner = owner.clone();
            dialog
                .width(px(400.))
                .title(Self::quick_connect_title())
                .min_h_0()
                .close_button(false)
                .child(form.clone())
                .on_ok(move |_, win, cx| {
                    let address = form.read(cx).input.read(cx).value();
                    if let Ok(Err(key)) = owner.update(cx, |w, cx| {
                        w.quick_connect_at(anchor, split, &address, win, cx)
                    }) {
                        form.update(cx, |form, cx| {
                            form.error = Some(key);
                            form.input.update(cx, |field, cx| field.focus(win, cx));
                            cx.notify();
                        });
                        return false;
                    }
                    true
                })
        });
        input.update(cx, |field, cx| field.focus(win, cx));
    }

    fn quick_connect_title() -> Div {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(Icon::new(assets::IconName::Zap).small())
            .child(label("ssh.sidebar.quick_connect"))
    }

    pub(crate) fn home_host_row(&self, cx: &Context<Self>) -> Div {
        let hint = |item: menus::Item| {
            div()
                .text_xs()
                .px_1p5()
                .rounded_sm()
                .border_1()
                .border_color(cx.theme().border.opacity(0.58))
                .bg(cx.theme().button_active.opacity(0.68))
                .child(itinavis::shortcut(item.default_key()))
        };
        let address = Input::new(&self.enter_host)
            .id("enter-host")
            .aria_label(label("ssh.quick.enter"))
            .cleanable(true);
        let quick = Button::new("home-quick-connect")
            .occlude()
            .h_8()
            .w_8()
            .flex_shrink_0()
            .icon(assets::IconName::Zap)
            .accessibility_label(label("ssh.sidebar.quick_connect"))
            .tooltip(format!(
                "{}  {}",
                label("ssh.sidebar.quick_connect"),
                itinavis::shortcut("Enter")
            ))
            .on_click(cx.listener(|w, _, win, cx| w.quick_connect_from_home(win, cx)));
        let settings = Button::new("empty-ssh")
            .occlude()
            .w_full()
            .h_9()
            .icon(assets::IconName::Link)
            .accessibility_label(label("ssh.quick.connect"))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(label("ssh.quick.connect")),
            )
            .child(hint(menus::Item::Connect))
            .on_click(cx.listener(|w, _, win, cx| w.connect_from_home(win, cx)));
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap_2()
            .when(menus::Item::EnterHost.available(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .id("quick-connect-title")
                                .test_support()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_sm()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(label("ssh.sidebar.quick_connect")),
                                )
                                .child(hint(menus::Item::EnterHost)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().flex_1().min_w_0().child(address))
                                .child(quick),
                        )
                        .when_some(self.enter_host_error, |d, key| {
                            d.child(address_error("quick-home-error", key, cx))
                        }),
                )
            })
            .child(settings)
    }

    pub(crate) fn connection_form_at_startup() -> bool {
        settings::config_file("quick-connect.json")
            .and_then(|path| settings::read_json(&path))
            .unwrap_or(false)
    }

    pub(crate) fn open_connection_form(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.connection_form_at(self.active, None, "", win, cx);
    }
    pub(crate) fn connection_form_at(
        &mut self,
        anchor: PaneId,
        split: Option<SplitAxis>,
        address: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !menus::Item::Connect.available() {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        let parsed = parse_address(address);
        let error = if address.is_empty() {
            None
        } else {
            parsed.as_ref().err().copied()
        };
        let Address {
            host,
            user,
            kind,
            port,
        } = parsed.unwrap_or_else(|_| Address {
            host: String::new(),
            user: String::new(),
            kind: Kind::Ssh(Mode::Terminal),
            port: 22,
        });
        // Keep explicit protocols intact. Never fall back to plaintext for a typed host.
        let (kind, port) = if address.is_empty() && !kind.available() {
            let default = Kind::all().find(|k| k.available()).unwrap_or(kind);
            (default, default.port())
        } else {
            (kind, port)
        };
        let accounts = access::accounts();
        let host = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("ssh.host"))
                .default_value(host)
        });
        let gateway = self
            .files
            .get(&anchor)
            .and_then(|s| s.session.as_ref())
            .filter(|s| s.has_ssh_transport() && !s.disconnected() && !self.locked(anchor, cx))
            .map(Arc::downgrade);
        let form = cx.new(|cx| ConnectionForm {
            anchor,
            split,
            kind,
            host: host.clone(),
            stream: matches!(kind, Kind::Stream(_)).then(|| StreamFields::for_connection(win, cx)),
            gateway,
            via: false,
            user: cx.new(|cx| {
                InputState::new(win, cx)
                    .placeholder(profiles::system_user())
                    .default_value(user)
            }),
            port: cx.new(|cx| {
                InputState::new(win, cx).default_value(if port == 0 {
                    String::new()
                } else {
                    port.to_string()
                })
            }),
            key: cx
                .new(|cx| InputState::new(win, cx).placeholder(label("ssh.authentication.auto"))),
            method: Method::Auto,
            account: None,
            save: false,
            tab: true,
            startup: Self::connection_form_at_startup(),
            error: error
                .or_else(|| (!kind.available()).then_some("plugins.unavailable"))
                .or_else(|| accounts.as_ref().err().copied()),
            accounts: accounts.unwrap_or_default(),
        });
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let (owner, form) = (owner.clone(), form.clone());
            d.confirm()
                .width(px(565.))
                .title(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(Icon::new(assets::IconName::Link).small())
                        .child(label("ssh.quick.title")),
                )
                .footer(buttons("ssh.login"))
                .child(form.clone())
                .on_ok(move |_, win, cx| {
                    form.update(cx, |form, cx| {
                        match owner.update(cx, |w, cx| form.submit(w, win, cx)) {
                            Ok(Err(key)) => {
                                form.error = Some(key);
                                cx.notify();
                                false
                            }
                            _ => true,
                        }
                    })
                })
        });
        // Let the dialog remember the workspace focus before moving it to the host.
        if kind.uses_host() {
            host.update(cx, |f, cx| f.focus(win, cx));
        }
    }
}

impl ConnectionForm {
    fn submit(
        &self,
        w: &mut Workspace,
        win: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Result<(), &'static str> {
        let read = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        if !self.kind.available() {
            return Err("plugins.unavailable");
        }
        let (anchor, split) = (self.anchor, self.split);
        let mode = match self.kind {
            Kind::Ssh(mode) => mode,
            Kind::Stream(kind) => {
                let profile = self
                    .stream
                    .as_ref()
                    .and_then(|fields| fields.profile(kind, &self.host, &self.port, cx))
                    .ok_or("stream.invalid")?;
                defer_stream(anchor, split, profile, win, cx);
                return Ok(());
            }
        };
        let host = read(&self.host);
        if !itinavis_ssh::valid_host(&host) {
            return Err("ssh.profile.invalid_host");
        }
        let port = read(&self.port)
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or("ssh.profile.invalid_port")?;
        let owner = cx.weak_entity();
        let via = if self.via {
            let session = self
                .gateway
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .filter(|s| {
                    !w.locked(anchor, cx)
                        && w.files
                            .get(&anchor)
                            .and_then(|slot| slot.session.as_ref())
                            .is_some_and(|active| Arc::ptr_eq(active, s))
                })
                .ok_or("ssh.jump.gone")?;
            Some(
                session
                    .connection
                    .as_ref()
                    .and_then(|s| s.gateway())
                    .ok_or("ssh.jump.gone")?,
            )
        } else {
            None
        };
        let (user, key, method, password) = if let Some(i) = self.account {
            let a = &self.accounts[i];
            if !access::accounts()?.contains(a) {
                return Err("ssh.profile.conflict");
            }
            (a.user.clone(), a.key.clone(), a.method, a.password()?)
        } else {
            let user = read(&self.user);
            let key = if matches!(self.method, Method::Key | Method::Auto) {
                read(&self.key)
            } else {
                String::new()
            };
            (user, key, self.method, Default::default())
        };
        let mut profile = ssh_profile(host, port, mode, user, key, method)?;
        let target = match split {
            Some(axis) => Destination::Split(axis),
            None if !self.tab => Destination::Neighbor,
            None => Destination::Tab,
        };
        if self.save {
            w.save_quick_profile(&mut profile, cx)?;
        }
        let mut req = Request::from_profile(&profile, &catalog::Catalog::default(), anchor);
        req.target = target;
        req.options.password = password.to_string();
        req.via = via;
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| w.queue_connections(vec![req], win, cx));
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
