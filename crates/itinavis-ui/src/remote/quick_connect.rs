//! Quick connect is shared by the toolbar, new tab menu and server sidebar.
use super::*;
use access::{Account, Method};
use itinavis_local::transport::{Endpoint, LineEnding, Profile as Stream, Protocol};
mod form;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ssh(Mode),
    Telnet,
    Tls,
    Raw,
}

impl Kind {
    fn title(self) -> String {
        match self {
            Self::Ssh(Mode::Terminal) => "SSH".into(),
            Self::Ssh(Mode::Files) => "SFTP".into(),
            Self::Ssh(Mode::Both) => label("ssh.quick.both"),
            Self::Telnet => "Telnet".into(),
            Self::Tls => "Telnet/TLS".into(),
            Self::Raw => "Raw TCP".into(),
        }
    }

    fn port(self) -> u16 {
        match self {
            Self::Ssh(_) => 22,
            Self::Telnet => 23,
            Self::Tls => 992,
            Self::Raw => 0,
        }
    }

    fn available(self) -> bool {
        match self {
            Self::Ssh(mode) => SshChannels::current().resolve(Some(mode)) == Some(mode),
            Self::Telnet | Self::Tls => enabled(Plugin::Telnet),
            Self::Raw => enabled(Plugin::Raw),
        }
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
                "telnet" => Kind::Telnet,
                "telnets" => Kind::Tls,
                "tcp" => Kind::Raw,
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
            .filter(|p: &u16| *p > 0)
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

struct QuickConnect {
    anchor: PaneId,
    split: Option<SplitAxis>,
    kind: Kind,
    host: Entity<InputState>,
    user: Entity<InputState>,
    port: Entity<InputState>,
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

impl Workspace {
    pub(crate) fn enter_host_input(win: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(label("ssh.quick.enter")));
        cx.subscribe_in(&input, win, |w, input, event, win, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && !input.read(cx).value().trim().is_empty()
            {
                w.quick_connect_from_home(win, cx);
            }
        })
        .detach();
        input
    }

    pub(crate) fn quick_connect_from_home(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let address = self.enter_host.read(cx).value().trim().to_owned();
        self.enter_host
            .update(cx, |field, cx| field.set_value("", win, cx));
        self.quick_connect_at(self.active, None, &address, win, cx);
    }

    pub(crate) fn enter_host_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(win, cx).placeholder("user@host:22"));
        let field = input.clone();
        let owner = cx.weak_entity();
        win.open_dialog(cx, move |dialog, _, _| {
            let field = field.clone();
            let owner = owner.clone();
            dialog
                .width(px(400.))
                .title(label("ssh.quick.enter"))
                .min_h_0()
                .close_button(false)
                .child(
                    Input::new(&field)
                        .id("enter-host-dialog")
                        .aria_label(label("ssh.quick.enter"))
                        .cleanable(true),
                )
                .on_ok(move |_, win, cx| {
                    let address = field.read(cx).value().trim().to_owned();
                    if address.is_empty() {
                        return false;
                    }
                    // Restore the previous focus before opening the connection settings.
                    let owner = owner.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            w.quick_connect_at(w.active, None, &address, win, cx)
                        });
                    });
                    true
                })
        });
        input.update(cx, |field, cx| field.focus(win, cx));
    }

    pub(crate) fn home_host_row(&self, cx: &Context<Self>) -> Div {
        let button = Button::new("empty-ssh")
            .occlude()
            .small()
            .compact()
            .h_8()
            .flex_shrink_0()
            .label(label("ssh.quick.quick"))
            .icon(assets::IconName::Zap)
            .accessibility_label(label("ssh.quick.quick"))
            .tooltip(format!(
                "{}  {}",
                label("ssh.quick.quick"),
                itinavis::shortcut("Alt+Q")
            ))
            .on_click(cx.listener(|w, _, win, cx| w.quick_connect_from_home(win, cx)));
        div()
            .flex()
            .w_full()
            .items_center()
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.enter_host)
                        .id("enter-host")
                        .aria_label(label("ssh.quick.enter"))
                        .suffix(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(itinavis::shortcut("Alt+R")),
                        )
                        .cleanable(true),
                ),
            )
            .child(button)
    }

    pub(crate) fn quick_at_startup() -> bool {
        settings::config_file("quick-connect.json")
            .and_then(|path| settings::read_json(&path))
            .unwrap_or(false)
    }

    pub(crate) fn quick_connect(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.quick_connect_at(self.active, None, "", win, cx);
    }
    pub(crate) fn quick_connect_at(
        &mut self,
        anchor: PaneId,
        split: Option<SplitAxis>,
        address: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !menus::Item::QuickConnect.available() {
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
            let default = [Kind::Ssh(Mode::Files), Kind::Tls, Kind::Raw]
                .into_iter()
                .find(|k| k.available())
                .unwrap_or(kind);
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
        let form = cx.new(|cx| QuickConnect {
            anchor,
            split,
            kind,
            host: host.clone(),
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
            startup: Self::quick_at_startup(),
            error: error.or_else(|| accounts.as_ref().err().copied()),
            accounts: accounts.unwrap_or_default(),
        });
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let (owner, form) = (owner.clone(), form.clone());
            d.confirm()
                .width(px(565.))
                .title(label("ssh.sidebar.quick_connect"))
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
        host.update(cx, |f, cx| f.focus(win, cx));
    }
}

impl QuickConnect {
    fn submit(
        &self,
        w: &mut Workspace,
        win: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Result<(), &'static str> {
        let read = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let host = read(&self.host);
        if !itinavis_ssh::valid_host(&host) {
            return Err("ssh.profile.invalid_host");
        }
        let port = read(&self.port)
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or("ssh.profile.invalid_port")?;
        if !self.kind.available() {
            return Err("plugins.unavailable");
        }
        let (anchor, split) = (self.anchor, self.split);
        let owner = cx.weak_entity();
        let mode = match self.kind {
            Kind::Ssh(mode) => mode,
            other => {
                let protocol = match other {
                    Kind::Telnet => Protocol::Telnet,
                    Kind::Tls => Protocol::TelnetTls,
                    _ => Protocol::Raw,
                };
                let profile = Stream {
                    endpoint: Endpoint::Tcp {
                        protocol,
                        host,
                        port,
                    },
                    emulation: Emulation::default(),
                    line_ending: LineEnding::CrLf,
                };
                win.defer(cx, move |win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        w.open_stream(
                            anchor,
                            profile,
                            crate::terminal::StreamTarget::New(split),
                            win,
                            cx,
                        )
                    });
                });
                return Ok(());
            }
        };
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
            (
                if user.is_empty() {
                    profiles::system_user()
                } else {
                    user
                },
                key,
                self.method,
                Default::default(),
            )
        };
        validate_ssh_defaults(&user, &key)?;
        let mut profile = catalog::Profile {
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
