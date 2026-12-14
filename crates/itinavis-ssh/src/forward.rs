//! Fixed TCP forwards and local SOCKS5. The authenticated transport owns the
//! listeners and streams. A disconnected transport must release local ports
//! even when a file pane still holds its SFTP runtime.
use super::{ChannelHandle, ConnectError, Guide, HostKey, Stage, client, login};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr},
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::timeout,
};
mod socks;

const LOOPBACK: &str = "127.0.0.1";
const DIAL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_STREAMS: usize = 64;

/// Bind IPv4 loopback on the client (local) or SSH server (remote).
/// Only explicitly enabled rules start listeners. Dynamic rules are local only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PortForward {
    pub enabled: bool,
    pub remote: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dynamic: bool,
    pub listen_port: u16,
    pub host: String,
    pub port: u16,
}

impl PortForward {
    pub fn validate(&self) -> bool {
        self.listen_port != 0
            && if self.dynamic {
                !self.remote && self.port == 0 && self.host.is_empty()
            } else {
                self.port != 0 && valid_destination(&self.host)
            }
    }
}

fn valid_destination(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        })
}

type RemotePorts = Arc<OnceLock<HashMap<u16, PortForward>>>;
type Ssh = Arc<client::Handle<HostKey>>;

pub(super) struct Incoming {
    // Drop this sender when russh drops its handler, including on network loss.
    _lifetime: async_channel::Sender<()>,
    ports: RemotePorts,
    streams: JoinSet<()>,
}

pub(super) struct Listeners {
    closed: async_channel::Receiver<()>,
    ports: RemotePorts,
}

pub(super) fn prepare(rules: &[PortForward]) -> (Option<Incoming>, Option<Listeners>) {
    if !rules.iter().any(|rule| rule.enabled) {
        return (None, None);
    }
    let (lifetime, closed) = async_channel::bounded(1);
    let ports = RemotePorts::default();
    let incoming = Incoming {
        _lifetime: lifetime,
        ports: ports.clone(),
        streams: JoinSet::new(),
    };
    (Some(incoming), Some(Listeners { closed, ports }))
}

impl Listeners {
    pub(super) async fn start(
        self,
        ssh: &Ssh,
        rules: &[PortForward],
        guide: Option<&Guide>,
    ) -> Result<(), ConnectError> {
        let mut used = HashSet::new();
        let mut remote = HashMap::new();
        let mut local = Vec::new();
        for rule in rules.iter().filter(|rule| rule.enabled) {
            let port = rule.listen_port;
            if let Some(guide) = guide {
                login::stage(&guide.events, Stage::Forward(port)).await?;
            }
            if !rule.validate() || !used.insert((rule.remote, port)) {
                return Err(ConnectError::InvalidForward(port));
            }
            if rule.remote {
                timeout(DIAL_TIMEOUT, ssh.tcpip_forward(LOOPBACK, port.into()))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .ok_or(ConnectError::RemoteForward(port))?;
                remote.insert(port, rule.clone());
            } else {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
                    .await
                    .map_err(|_| ConnectError::LocalForward(port))?;
                local.push((listener, rule.clone()));
            }
        }
        // Activate only after every listener has been accepted. A failed
        // setup drops the SSH connection and all pending listeners together.
        let _ = self.ports.set(remote);
        for (listener, rule) in local {
            tokio::spawn(serve(listener, ssh.clone(), rule, self.closed.clone()));
        }
        Ok(())
    }
}

async fn serve(
    listener: TcpListener,
    ssh: Ssh,
    rule: PortForward,
    closed: async_channel::Receiver<()>,
) {
    let mut streams = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = closed.recv() => return,
            Some(_) = streams.join_next(), if !streams.is_empty() => (),
            accepted = listener.accept(), if streams.len() < MAX_STREAMS => {
                let Ok((mut stream, source)) = accepted else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                if !source.ip().is_loopback() {
                    continue;
                }
                let ssh = ssh.clone();
                let target = rule.host.clone();
                streams.spawn(async move {
                    let (target, port) = if rule.dynamic {
                        match timeout(DIAL_TIMEOUT, socks::request(&mut stream)).await {
                            Ok(Ok(destination)) => destination,
                            _ => return,
                        }
                    } else { (target, rule.port) };
                    let channel = ssh.channel_open_direct_tcpip(
                        target,
                        port.into(),
                        source.ip().to_string(),
                        source.port().into(),
                    );
                    let Ok(Ok(channel)) = timeout(DIAL_TIMEOUT, channel).await else {
                        if rule.dynamic {
                            let _ = socks::reply(&mut stream, 1).await;
                        }
                        return;
                    };
                    if rule.dynamic && socks::reply(&mut stream, 0).await.is_err() { return; }
                    let _ = copy_bidirectional(&mut stream, &mut channel.into_stream()).await;
                });
            }
        }
    }
}

impl Incoming {
    fn destination(&self, address: &str, port: u32, origin: &str) -> Option<&PortForward> {
        // Never take a destination from a server request. An SSH server that
        // bound a wider interface must not grant non-loopback clients access.
        if address != LOOPBACK || !origin.parse::<IpAddr>().ok()?.is_loopback() {
            return None;
        }
        self.ports.get()?.get(&u16::try_from(port).ok()?)
    }

    pub(super) fn open(
        &mut self,
        address: &str,
        port: u32,
        origin: &str,
        channel: ChannelHandle,
        reply: client::ChannelOpenHandle,
    ) {
        while self.streams.try_join_next().is_some() {}
        if self.streams.len() >= MAX_STREAMS {
            return;
        }
        let Some(rule) = self.destination(address, port, origin).cloned() else {
            return;
        };
        // Do not block the SSH event loop on a local DNS lookup or connection.
        self.streams.spawn(async move {
            let connect = TcpStream::connect((rule.host.as_str(), rule.port));
            if let Ok(Ok(mut stream)) = timeout(DIAL_TIMEOUT, connect).await {
                reply.accept().await;
                let _ = copy_bidirectional(&mut stream, &mut channel.into_stream()).await;
            } else {
                reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Transport;

    #[test]
    fn only_explicit_valid_rules_can_start() {
        let mut rule = PortForward {
            host: "db.example".into(),
            port: 3306,
            listen_port: 3307,
            ..Default::default()
        };
        assert!(rule.validate());
        let (incoming, listeners) = prepare(std::slice::from_ref(&rule));
        assert!(incoming.is_none() && listeners.is_none());
        for host in [
            "",
            "db..example",
            "db:3306",
            "user@db",
            "*",
            "x\r\n",
            "db/path",
        ] {
            rule.host = host.into();
            assert!(!rule.validate());
        }
        rule.host = "::1".into();
        assert!(rule.validate());
        rule.listen_port = 0;
        assert!(!rule.validate());
    }

    #[test]
    fn remote_requests_need_a_confirmed_loopback_listener() {
        let rule = PortForward {
            enabled: true,
            remote: true,
            dynamic: false,
            host: LOOPBACK.into(),
            port: 8080,
            listen_port: 8081,
        };
        let (incoming, listeners) = prepare(std::slice::from_ref(&rule));
        let incoming = incoming.unwrap();
        assert!(incoming.destination(LOOPBACK, 8081, LOOPBACK).is_none());
        listeners
            .unwrap()
            .ports
            .set(HashMap::from([(8081, rule.clone())]))
            .unwrap();
        assert_eq!(incoming.destination(LOOPBACK, 8081, LOOPBACK), Some(&rule));
        for (address, port, origin) in [
            (LOOPBACK, 8082, LOOPBACK),
            (LOOPBACK, 65536 + 8081, LOOPBACK),
            ("0.0.0.0", 8081, LOOPBACK),
            (LOOPBACK, 8081, "192.0.2.1"),
        ] {
            assert!(incoming.destination(address, port, origin).is_none());
        }
    }

    #[test]
    fn transport_defaults_keep_existing_timers_and_allow_disabling_keepalives() {
        let mut options = Transport::default();
        assert_eq!(options.timeout(), Duration::from_secs(30));
        assert_eq!(options.keepalive(), Some(Duration::from_secs(30)));
        options.keepalive_secs = Some(0);
        options.connect_timeout_secs = Some(4);
        assert!(options.keepalive().is_none());
        assert_eq!(options.timeout(), Duration::from_secs(4));
    }
}
