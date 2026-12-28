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

/// Also accept one record per line with a named header, e.g.
/// hostname,session_name,folder,username,port,protocol. Never infer columns
/// from the first record or display ignored fields in the preview.
struct Columns {
    delimiter: u8,
    names: Vec<String>,
}

fn fields(line: &str, delimiter: u8) -> Result<csv::StringRecord, &'static str> {
    csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .trim(csv::Trim::All)
        .from_reader(line.as_bytes())
        .records()
        .next()
        .ok_or(ADDRESS)?
        .map_err(|_| ADDRESS)
}

impl Columns {
    fn header(line: &str) -> Result<Option<Self>, &'static str> {
        let Some(delimiter) = line.bytes().find(|b| matches!(b, b',' | b';' | b'\t')) else {
            return Ok(None);
        };
        let mut names = Vec::new();
        for field in &fields(line, delimiter)? {
            let name = field.to_ascii_lowercase().replace(['_', ' ', '-'], "");
            let name = match name.as_str() {
                "host" | "hostname" => "hostname",
                "name" | "sessionname" => "sessionname",
                "username" | "user" => "username",
                "group" | "folder" => "folder",
                "port" | "protocol" | "description" => name.as_str(),
                _ => "",
            };
            if !name.is_empty() && names.iter().any(|n| n == name) {
                return Err(INVALID);
            }
            names.push(name.to_owned());
        }
        Ok(names
            .iter()
            .any(|n| n == "hostname")
            .then_some(Self { delimiter, names }))
    }

    fn profile(&self, line: &str, draft: &Catalog) -> Result<Profile, &'static str> {
        let row = fields(line, self.delimiter)?;
        if row.len() != self.names.len() {
            return Err(ADDRESS);
        }
        let get = |key: &str| {
            self.names
                .iter()
                .position(|k| k == key)
                .and_then(|i| row.get(i))
                .unwrap_or("")
        };
        let host = get("hostname");
        if host.is_empty() || host.contains(['@', '/', '\\']) {
            return Err(ADDRESS);
        }
        let mut profile = text_profile(host, draft)?;
        if profile.port != 22
            || (host.contains(':')
                && host.parse::<std::net::Ipv6Addr>().is_err()
                && !host.ends_with(']'))
        {
            return Err(ADDRESS);
        }
        profile.name = match get("sessionname") {
            "" => host,
            name => name,
        }
        .to_owned();
        profile.group = get("folder").replace('\\', "/");
        profile.user = get("username").to_owned();
        if profile.user.contains([':', '@']) {
            return Err(ADDRESS);
        }
        if !get("port").is_empty() {
            profile.port = get("port")
                .parse::<u16>()
                .ok()
                .filter(|n| *n != 0)
                .ok_or(ADDRESS)?;
        }
        profile.prefs.mode = Some(match get("protocol").to_ascii_lowercase().as_str() {
            "" | "ssh" | "ssh2" => catalog::Mode::Terminal,
            "sftp" => catalog::Mode::Files,
            _ => return Err(ADDRESS),
        });
        if !get("description").is_empty() {
            profile.prefs.description = Some(get("description").into());
        }
        profile.validate()?;
        Ok(profile)
    }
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
            .map(|p| (p.group.clone(), p.name.to_lowercase()))
            .collect();
        let mut columns = None;
        let mut first = true;
        for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            // Leading and trailing tabs are empty columns in TSV records.
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if first {
                first = false;
                columns = Columns::header(line)?;
                if columns.is_some() {
                    continue;
                }
            }
            if plan.rows.len() >= 4096 {
                return Err(INVALID);
            }
            let number = format!("{line_label} {}", index + 1);
            let mut name = number.clone();
            let mut protocol = String::new();
            let mut group = String::new();
            let result = match &columns {
                Some(header) => header.profile(line, &draft),
                None => text_profile(trimmed, &draft),
            }
            .and_then(|profile| {
                draft.ensure_group(&profile.group)?;
                group.clone_from(&profile.group);
                name.clone_from(&profile.name);
                protocol = if profile.prefs.mode == Some(catalog::Mode::Files) {
                    "SFTP".into()
                } else {
                    "SSH".into()
                };
                if !names.insert((group.clone(), name.to_lowercase())) {
                    return Err("legacy.duplicate");
                }
                draft.profiles.push(profile.clone());
                Ok(profile)
            });
            plan.rows.push(Choice {
                title: if protocol.is_empty() {
                    number
                } else {
                    let folder = if group.is_empty() {
                        String::new()
                    } else {
                        format!("{group}/")
                    };
                    format!("{number} · {folder}{name} · {protocol}")
                },
                name,
                group,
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
fn import_text_table_understands_named_fields_and_ignores_secrets() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("list.csv");
    for sep in [",", ";", "\t"] {
        let text = concat!(
            "Session_Name,Hostname,User,Port,Folder,Protocol,Description,Password\n",
            "Build,vm.test,dev,2200,Cloud/West,SSH2,\"Test, one\",DO_NOT_IMPORT\n",
            "Build,other.test,dev,,Cloud/East,SFTP,,\n",
            "Build,duplicate.test,dev,22,Cloud/East,SSH,,\n",
            "Bad,invalid.test,dev,70000,,SSH,,\n",
            "Too,few,columns\n"
        );
        std::fs::write(&path, text.replace(',', sep)).unwrap();
        let base = Catalog::default();
        let plan = Plan::read_text(&path, &base).unwrap();
        let saved = plan.apply(&base).unwrap();
        assert_eq!(
            saved.profiles.len(),
            2,
            "{sep:?} {:?}",
            plan.rows.iter().map(|r| r.reason).collect::<Vec<_>>()
        );
        let first = &saved.profiles[0];
        assert_eq!(
            (first.name.as_str(), first.group.as_str(), first.port),
            ("Build", "Cloud/West", 2200)
        );
        assert_eq!(first.prefs.description, Some(format!("Test{sep} one")));
        assert_eq!(saved.profiles[1].prefs.mode, Some(catalog::Mode::Files));
        assert!(
            !serde_json::to_string(&saved)
                .unwrap()
                .contains("DO_NOT_IMPORT")
        );
        assert!(plan.rows.iter().all(|r| !r.title.contains("DO_NOT_IMPORT")));
        assert!(plan.rows[2..].iter().all(|r| !r.checked));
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
