//! Quick connect is shared by the toolbar, new tab menu and server sidebar.
use super::*;
use crate::terminal::{StreamFields, StreamKind, StreamTarget};
use access::{Account, Method};
use gpui_kit::component::{Icon, dialog::DialogId};
use itinavis_local::transport::{Endpoint, LineEnding, Profile as Stream, Protocol};
mod form;
mod pending;
pub(crate) use pending::PendingQuickConnect;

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

// Keep the typed port for correction, including an explicit empty port.
// Reject embedded passwords and unsupported schemes before prefilling fields.
struct AddressParts<'a> {
    host: &'a str,
    user: &'a str,
    port: Option<&'a str>,
    kind: Kind,
}

fn split_address(raw: &str) -> Result<AddressParts<'_>, &'static str> {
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
    if (!host.is_empty() && !itinavis_ssh::valid_host(host))
        || port.is_some_and(|p| p.contains(['/', '\\', '?', '#', ':']))
    {
        return Err(INVALID);
    }
    Ok(AddressParts {
        host,
        user,
        port,
        kind,
    })
}

fn parse_port(port: &str) -> Result<u16, &'static str> {
    port.parse()
        .ok()
        .filter(|p: &u16| *p > 0 && port.bytes().all(|c| c.is_ascii_digit()))
        .ok_or("ssh.profile.invalid_port")
}

impl AddressParts<'_> {
    fn validate(&self) -> Result<u16, &'static str> {
        if self.host.is_empty() {
            return Err("ssh.quick.invalid");
        }
        match self.port {
            Some(port) => parse_port(port),
            None if self.kind.port() == 0 => Err("ssh.profile.invalid_port"),
            None => Ok(self.kind.port()),
        }
    }
}

fn parse_address(raw: &str) -> Result<Address, &'static str> {
    let parts = split_address(raw)?;
    Ok(Address {
        port: parts.validate()?,
        host: parts.host.to_owned(),
        user: parts.user.to_owned(),
        kind: parts.kind,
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
    owner: WeakEntity<Workspace>,
    anchor: PaneId,
    split: Option<SplitAxis>,
    input: Entity<InputState>,
    error: Option<&'static str>,
    dialog: Option<DialogId>,
    connecting: bool,
}

impl QuickConnectDialog {
    fn open_connection_form(&self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        if menus::Item::connection_shortcut(&event.keystroke) != Some(menus::Item::Connect) {
            return;
        }
        let Some(id) = self.dialog else { return };
        win.prevent_default();
        cx.stop_propagation();
        let address = self.input.read(cx).value();
        let dialog = cx.weak_entity();
        win.close_dialog_by_id(id, cx);
        let _ = self.owner.update(cx, |w, cx| {
            w.cancel_quick_connect(Some(dialog), None, cx);
            w.connection_form_at(self.anchor, self.split, address.trim(), win, cx);
        });
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        if self.connecting {
            let dialog = cx.weak_entity();
            let address = self.input.read(cx).value();
            if self
                .owner
                .update(cx, |w, cx| {
                    w.cancel_quick_connect(Some(dialog), Some(&address), cx)
                })
                .unwrap_or(false)
            {
                self.connecting = false;
            }
        }
        self.error = None;
        cx.notify();
    }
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
            .capture_key_down(
                cx.listener(|form, event, win, cx| form.open_connection_form(event, win, cx)),
            )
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
            .when(self.connecting, |d| {
                d.child(div().text_sm().child(label("ssh.connecting")))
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
        cx.subscribe_in(&input, win, |w, field, event, win, cx| match event {
            InputEvent::PressEnter { .. } => w.quick_connect_from_home(win, cx),
            InputEvent::Change => {
                w.cancel_quick_connect(None, Some(&field.read(cx).value()), cx);
                if w.enter_host_error.take().is_some() {
                    cx.notify();
                }
            }
            _ => {}
        })
        .detach();
        input
    }

    pub(crate) fn connect_from_home(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.cancel_quick_connect(None, None, cx);
        let address = self.enter_host.read(cx).value().trim().to_owned();
        self.connection_form_at(self.active, None, &address, win, cx);
    }

    fn quick_connect_from_home(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let address = self.enter_host.read(cx).value();
        self.enter_host_error = None;
        if let Err(key) = self.quick_connect_at(self.active, None, &address, None, win, cx) {
            self.enter_host_error = Some(key);
            self.enter_host.update(cx, |input, cx| input.focus(win, cx));
            cx.notify();
        }
    }

    fn quick_connect_at(
        &mut self,
        anchor: PaneId,
        split: Option<SplitAxis>,
        address: &str,
        dialog: Option<WeakEntity<QuickConnectDialog>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.cancel_quick_connect(dialog.clone(), Some(address), cx);
        if self.pending_quick_connect.is_some() {
            return Ok(());
        }
        let Address {
            host,
            user,
            port,
            kind,
        } = parse_address(address)?;
        if !kind.available() {
            return Err("plugins.unavailable");
        }
        match kind {
            Kind::Ssh(mode) => {
                let profile = ssh_profile(host, port, mode, user, String::new(), Method::Auto)?;
                let mut request =
                    Request::from_profile(&profile, &catalog::Catalog::default(), anchor);
                request.quick_connect = Some(self.begin_quick_connect(anchor, address, dialog, cx));
                if let Some(axis) = split {
                    request.target = Destination::Split(axis);
                }
                self.queue_connections(vec![request], win, cx);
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
                let id = self.begin_quick_connect(anchor, address, dialog, cx);
                self.open_stream(
                    anchor,
                    profile,
                    StreamTarget::QuickConnect(id, split),
                    win,
                    cx,
                );
            }
            Kind::Stream(_) => return Err("ssh.quick.invalid"),
        }
        cx.notify();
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
        self.cancel_quick_connect(None, None, cx);
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(HOST_EXAMPLE));
        let owner = cx.weak_entity();
        let form = cx.new(|cx: &mut Context<QuickConnectDialog>| {
            cx.subscribe(&input, |form, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    form.edited(cx);
                }
            })
            .detach();
            QuickConnectDialog {
                owner,
                anchor,
                split,
                input: input.clone(),
                error: None,
                dialog: None,
                connecting: false,
            }
        });
        let owner = cx.weak_entity();
        let content = form.clone();
        let id = win.open_dialog(cx, move |dialog, _, _| {
            let form = content.clone();
            let owner = owner.clone();
            let cancel = owner.clone();
            let closing = form.downgrade();
            dialog
                .width(px(400.))
                .title(Self::quick_connect_title())
                .min_h_0()
                .close_button(false)
                .child(form.clone())
                .on_close(move |_, _, cx| {
                    let _ = cancel.update(cx, |w, cx| {
                        w.cancel_quick_connect(Some(closing.clone()), None, cx)
                    });
                })
                .on_ok(move |_, win, cx| {
                    let address = form.read(cx).input.read(cx).value();
                    if let Ok(result) = owner.update(cx, |w, cx| {
                        w.quick_connect_at(anchor, split, &address, Some(form.downgrade()), win, cx)
                    }) {
                        form.update(cx, |form, cx| {
                            form.error = result.err();
                            form.connecting = result.is_ok();
                            form.input.update(cx, |field, cx| field.focus(win, cx));
                            cx.notify();
                        });
                        return false;
                    }
                    true
                })
        });
        form.update(cx, |form, _| form.dialog = Some(id));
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
                        })
                        .when(
                            self.pending_quick_connect
                                .as_ref()
                                .is_some_and(|p| p.read(cx).dialog.is_none()),
                            |d| d.child(div().text_sm().child(label("ssh.connecting"))),
                        ),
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
        let parsed = split_address(address);
        let error = if address.is_empty() {
            None
        } else {
            parsed
                .as_ref()
                .map_err(|key| *key)
                .and_then(AddressParts::validate)
                .err()
        };
        let AddressParts {
            host,
            user,
            kind,
            port,
        } = parsed.unwrap_or(AddressParts {
            host: "",
            user: "",
            kind: Kind::Ssh(Mode::Terminal),
            port: None,
        });
        // Keep explicit protocols intact. Never fall back to plaintext for a typed host.
        let kind = if address.is_empty() && !kind.available() {
            Kind::all().find(|k| k.available()).unwrap_or(kind)
        } else {
            kind
        };
        let port = match port {
            Some(value) => value.to_owned(),
            None if kind.port() == 0 => String::new(),
            None => kind.port().to_string(),
        };
        let accounts = access::accounts();
        let host = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("ssh.host"))
                .default_value(host.to_owned())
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
                    .default_value(user.to_owned())
            }),
            port: cx.new(|cx| InputState::new(win, cx).default_value(port)),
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
        let focus = if error == Some("ssh.profile.invalid_port") {
            form.read(cx).port.clone()
        } else {
            host
        };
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
        // Let the dialog remember the workspace focus before moving to a field.
        if kind.uses_host() {
            focus.update(cx, |f, cx| f.focus(win, cx));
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
                if matches!(kind, StreamKind::Tcp(_)) {
                    parse_port(&read(&self.port))?;
                }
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
        let port = parse_port(&read(&self.port))?;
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
