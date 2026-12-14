//! Every imported rule starts disabled and
//! listeners are restricted to loopback, even for an original wildcard bind.
use super::{Node, Report, catalog::Preferences, field};
use itinavis_ssh::PortForward;

fn rule(value: &str, remote: bool, v3: bool) -> Option<(PortForward, bool)> {
    let mut fields = value.split('|').map(str::trim);
    if v3 && !matches!(fields.next()?, "0" | "1") {
        return None;
    }
    fields.next()?; // Free-form display label. Do not copy it.
    let listen = fields.next()?;
    let (bind, port) = listen.split_once(',').unwrap_or(("", listen));
    let narrowed = match bind {
        "" | "127.0.0.1" | "localhost" => false,
        "0.0.0.0" | "*" => true,
        _ => return None,
    };
    let dynamic = match fields.next()? {
        "1" => false,
        "0" if !remote => true,
        _ => return None,
    };
    let host = fields.next()?;
    let destination = fields.next()?;
    let rule = PortForward {
        enabled: false,
        remote,
        dynamic,
        listen_port: port.parse().ok()?,
        host: host.to_owned(),
        port: if dynamic && destination.is_empty() {
            0
        } else {
            destination.parse().ok()?
        },
    };
    if fields.any(|field| !field.is_empty()) || !rule.validate() {
        return None;
    }
    Some((rule, narrowed))
}

pub(super) fn apply(node: Node<'_, '_>, prefs: &mut Preferences, report: &mut Report) {
    for name in ["TCP No Delay", "TCP_NODELAY"] {
        if let Some(value) = field(node, "dword", name)
            && matches!(value, "0" | "1")
        {
            prefs.nodelay = Some(value == "1");
            report.review.remove(name);
            break;
        }
    }
    for name in ["IP Version", "Address Family"] {
        if let Some(value) = field(node, "dword", name).or_else(|| field(node, "string", name)) {
            prefs.address_family = match value.to_ascii_lowercase().as_str() {
                "0" | "any" | "auto" => Some(0),
                "4" | "ipv4" => Some(4),
                "6" | "ipv6" => Some(6),
                _ => continue,
            };
            report.review.remove(name);
            break;
        }
    }
    for name in [
        "Keep Alive Count Max",
        "ServerAliveCountMax",
        "Idle NO-OP Count Max",
    ] {
        if let Some(value) = field(node, "dword", name).and_then(|v| v.parse::<u8>().ok()) {
            prefs.keepalive_max = Some(u32::from(value));
            report.review.remove(name);
            break;
        }
    }
    if let Some(value) = field(node, "string", "Compression List") {
        prefs.compression = match value
            .to_ascii_lowercase()
            .split(',')
            .map(str::trim)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["none"] => Some(false),
            ["zlib@openssh.com", "none"] => Some(true),
            _ => None,
        };
        if let Some(compress) = prefs.compression {
            report.review.remove("Compression List");
            if !compress {
                // The level has no effect while compression is disabled.
                report.review.remove("Compression Level");
            }
        }
    }
    // NO-OP is transport traffic. Never import or send an "Idle String".
    prefs.keepalive_secs = match field(node, "dword", "Idle NO-OP Check") {
        Some("0") => Some(0),
        Some("1") => field(node, "dword", "Idle NO-OP Timeout")
            .and_then(|s| s.parse().ok())
            .filter(|n| (1..=3600).contains(n)),
        _ => None,
    };
    if prefs.keepalive_secs.is_some() {
        report.review.remove("Idle NO-OP Check");
        report.review.remove("Idle NO-OP Timeout");
    }
    for key in [
        "[SSH2] Connect Timeout",
        "Connect Timeout",
        "Connection Timeout",
    ] {
        if let Some(seconds) = field(node, "dword", key)
            .and_then(|s| s.parse().ok())
            .filter(|n| (1..=600).contains(n))
        {
            prefs.connect_timeout_secs = Some(seconds);
            report.review.remove(key);
            break;
        }
    }

    for (local, reverse, v3) in [
        ("Port Forward Table V3", "Reverse Forward Table V3", true),
        ("Port Forward Table V2", "Reverse Forward Table V2", false),
    ] {
        for (name, remote) in [(local, false), (reverse, true)] {
            let Some(table) = node
                .children()
                .find(|n| n.has_tag_name("array") && n.attribute("name") == Some(name))
            else {
                continue;
            };
            let mut complete = true;
            for child in table.children().filter(|n| n.is_element()) {
                let Some((entry, narrowed)) = child
                    .text()
                    .filter(|s| child.has_tag_name("string") && s.len() <= 1024)
                    .and_then(|s| rule(s, remote, v3))
                else {
                    complete = false;
                    continue;
                };
                if prefs.forwards.len() >= 256 {
                    complete = false;
                    break;
                }
                if !prefs.forwards.contains(&entry) {
                    prefs.forwards.push(entry);
                }
                complete &= !narrowed;
            }
            if complete {
                report.review.remove(name);
            }
        }
    }
}
