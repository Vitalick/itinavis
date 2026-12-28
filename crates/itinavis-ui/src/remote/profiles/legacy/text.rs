//! One SSH or SFTP address per line. A rejected line may include credentials,
//! so the preview identifies it by line number and never echoes the input.
use super::*;
use crate::remote::quick_connect::parse_ssh_address;

const INVALID: &str = "legacy.text.invalid";
const ADDRESS: &str = "legacy.text.address";

fn text_profile(line: &str, draft: &Catalog) -> Result<Profile, &'static str> {
    let (mode, host, user, port) = parse_ssh_address(line).map_err(|_| ADDRESS)?;
    if user.contains([',', ';', '%', '='])
        || user.contains(char::is_control)
        || !itinavis_ssh::valid_destination(&host)
    {
        return Err(ADDRESS);
    }
    let mut name = String::new();
    if !user.is_empty() {
        name.push_str(&user);
        name.push('@');
    }
    if host.contains(':') {
        name.push_str(&format!("[{host}]"));
    } else {
        name.push_str(&host);
    }
    if port != 22 {
        name.push_str(&format!(":{port}"));
    }
    if mode == catalog::Mode::Files {
        name.push_str(" (SFTP)");
    }
    let profile = Profile {
        id: draft.new_id(),
        name,
        group: String::new(),
        favorite: false,
        storage: None,
        host,
        user,
        port,
        private_key: String::new(),
        agent: None,
        prefs: catalog::Preferences {
            mode: Some(mode),
            ..Default::default()
        },
    };
    profile.validate()?;
    Ok(profile)
}

impl Plan {
    pub(super) fn read_text(path: &Path, base: &Catalog) -> Result<Self, &'static str> {
        let text = read_utf8(path, INVALID)?;
        // A base64 line from a key file could also look like a hostname.
        if text.contains("PRIVATE KEY-----") || text.contains("PuTTY-User-Key-File-") {
            return Err(INVALID);
        }
        let line_label = label("legacy.text.line");
        let mut plan = Self::default();
        let mut draft = base.clone();
        let mut names: BTreeSet<_> = base
            .profiles
            .iter()
            .filter(|p| p.group.is_empty())
            .map(|p| p.name.to_lowercase())
            .collect();
        for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if plan.rows.len() >= 4096 {
                return Err(INVALID);
            }
            let number = format!("{line_label} {}", index + 1);
            let mut name = number.clone();
            let mut protocol = String::new();
            let result = text_profile(line, &draft).and_then(|profile| {
                name.clone_from(&profile.name);
                protocol = if profile.prefs.mode == Some(catalog::Mode::Files) {
                    "SFTP".into()
                } else {
                    "SSH".into()
                };
                if !names.insert(name.to_lowercase()) {
                    return Err("legacy.duplicate");
                }
                draft.profiles.push(profile.clone());
                Ok(profile)
            });
            plan.rows.push(Choice {
                title: if protocol.is_empty() {
                    number
                } else {
                    format!("{number} · {name} · {protocol}")
                },
                name,
                group: String::new(),
                protocol,
                report: Report::default(),
                checked: result.is_ok(),
                reason: result.as_ref().err().copied(),
                profile: result.ok(),
            });
        }
        if plan.rows.is_empty() {
            return Err(INVALID);
        }
        Ok(plan.filter_plugins(blocker))
    }
}

#[test]
fn import_text_checks_addresses_and_hides_bad_lines() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("servers.txt");
    std::fs::write(
        &path,
        concat!(
            "\u{feff}# SSH and SFTP\r\n\r\n example.test \r\n",
            "ssh://example.TEST:22\n",
            "sftp://me@[2001:db8::1]:2200\n",
            "ssh://user:DO_NOT_IMPORT@example.test\n",
            "host:0\ntelnet://other.test\n",
            "user%3ADO_NOT_IMPORT@host\n",
        ),
    )
    .unwrap();
    let base = Catalog::default();
    let plan = Plan::read_text(&path, &base).unwrap();
    assert_eq!(plan.rows.len(), 7);
    assert_eq!(plan.rows[1].reason, Some("legacy.duplicate"));
    for row in &plan.rows[3..] {
        assert_eq!(row.reason, Some(ADDRESS));
        assert!(!row.selectable() && !row.checked);
        assert!(!row.title.contains("DO_NOT_IMPORT"));
        assert!(!row.name.contains("DO_NOT_IMPORT"));
    }
    let saved = plan.apply(&base).unwrap();
    let [ssh, sftp] = saved.profiles.as_slice() else {
        panic!("only the two valid addresses should be added");
    };
    assert_eq!(ssh.host, "example.test");
    assert_eq!(ssh.user, "");
    assert_eq!(ssh.port, 22);
    assert_eq!(ssh.prefs.mode, Some(catalog::Mode::Terminal));
    assert_eq!(sftp.host, "2001:db8::1");
    assert_eq!(sftp.user, "me");
    assert_eq!(sftp.port, 2200);
    assert_eq!(sftp.prefs.mode, Some(catalog::Mode::Files));
    assert!(
        saved
            .profiles
            .iter()
            .all(|p| p.private_key.is_empty() && p.agent.is_none())
    );
    assert!(
        !serde_json::to_string(&saved)
            .unwrap()
            .contains("DO_NOT_IMPORT")
    );
    let again = Plan::read_text(&path, &saved).unwrap();
    assert!(again.rows.iter().all(|row| !row.checked));
}

#[test]
fn import_text_rejects_empty_non_utf8_and_oversized_input() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("servers.txt");
    for bytes in [
        b"# comment\n\n".to_vec(),
        b"-----BEGIN OPENSSH PRIVATE KEY-----\nEXAMPLE\n".to_vec(),
        vec![0xff],
        vec![b' '; 4 * 1024 * 1024 + 1],
        b"invalid:0\n".repeat(4097),
    ] {
        std::fs::write(&path, bytes).unwrap();
        assert!(matches!(
            Plan::read_text(&path, &Catalog::default()),
            Err(INVALID)
        ));
    }
}
