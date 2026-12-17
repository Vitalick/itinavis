use super::{App, Location, bookmarks, label};
use itinavis_config::bookmarks::Owner;
use itinavis_storage::{Credentials, S3Profile};
use serde::{Deserialize, Serialize};
use std::io;

#[test]
fn tab_protocol_comes_from_the_storage_kind_and_scheme() {
    for (scheme, tag) in [("ftp", "FTP"), ("ftps", "FTPS"), ("FTPSI", "FTPS")] {
        let storage = Storage::Ftp {
            url: format!("{scheme}://s3.example.org"),
            user: "SSH".into(),
        };
        assert_eq!(storage.protocol(), tag);
    }
    for (collection, tag) in [(true, "WebDAV"), (false, "HTTPS")] {
        let storage = Storage::Web {
            url: "https://ftp.example.org/".into(),
            user: String::new(),
            collection,
            read_only: true,
        };
        assert_eq!(storage.protocol(), tag);
    }
    assert_eq!(
        Storage::S3 {
            settings: S3Profile::default(),
            ask: true
        }
        .protocol(),
        "S3"
    );
    assert_eq!(
        Storage::Rclone {
            remote: "ftp".into(),
            root: String::new()
        }
        .protocol(),
        "RCLONE"
    );
}

#[test]
fn catalog_roundtrips_with_disabled_network_plugins() {
    use super::catalog::{self, Catalog, Profile};
    use itinavis_plugins::enabled;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let s3 = Storage::S3 {
        settings: S3Profile {
            endpoint: "https://store.example.org".into(),
            bucket: "archive".into(),
            region: "us-east-1".into(),
            prefix: "docs".into(),
            path_style: true,
            ..Default::default()
        },
        ask: true,
    };
    let ftp = Storage::Ftp {
        url: "ftps://ftp.example.org/".into(),
        user: "demo".into(),
    };
    let mut before = Catalog::default();
    for (name, storage) in [("S3", Some(s3)), ("FTP", Some(ftp)), ("SSH", None)] {
        before.profiles.push(Profile {
            id: before.new_id(),
            name: name.into(),
            storage,
            group: String::new(),
            favorite: false,
            host: "demo.example.org".into(),
            port: 22,
            user: "demo".into(),
            private_key: String::new(),
            agent: None,
            prefs: Default::default(),
        });
    }
    // Simulate a catalogue written while all providers were installed.
    std::fs::write(&path, serde_json::to_vec(&before).unwrap()).unwrap();
    let mut edited = catalog::load(&path).unwrap();
    assert_eq!(edited, before);
    for profile in &edited.profiles {
        if let Some(storage) = &profile.storage
            && !enabled(storage.plugin().unwrap())
        {
            assert!(profile.unavailable());
            assert_eq!(
                storage.connect(None).err().unwrap().kind(),
                io::ErrorKind::Unsupported
            );
        }
    }
    edited.profiles[2].favorite = true;
    catalog::save(&path, &before, edited.clone()).unwrap();
    assert_eq!(catalog::load(&path).unwrap(), edited);
}

#[test]
fn unknown_storage_remains_inert_and_round_trips_without_losing_options() {
    let payload = serde_json::json!({"type":"future","settings":{"label":"future","v":[1,2]}});
    let value: Storage = serde_json::from_value(payload.clone()).unwrap();
    assert!(matches!(value, Storage::Unavailable(_)));
    assert!(value.validate().is_ok());
    assert!(value.connect(None).is_err());
    assert_eq!(serde_json::to_value(value).unwrap(), payload);
    if let Ok(invalid) =
        serde_json::from_value::<Storage>(serde_json::json!({"type":"s3","settings":42}))
    {
        assert!(invalid.validate().is_err());
    }
}

#[test]
fn web_profiles_reject_inline_secrets_and_scheme_changes() {
    for (url, valid) in [
        ("https://store.example.org/team/", true),
        ("http://localhost:9000/", true),
        ("https://user:token@store.example.org/", false),
        ("https://store.example.org/?signature=x", false),
        ("http://store.example.org/", false),
        ("ftp://store.example.org/", false),
    ] {
        let s = Storage::Web {
            url: url.into(),
            user: String::new(),
            collection: true,
            read_only: true,
        };
        assert_eq!(s.validate().is_ok(), valid);
    }
}

#[derive(Clone)]
pub(super) enum Login {
    S3(Credentials),
    Web(zeroize::Zeroizing<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Storage {
    S3 {
        settings: S3Profile,
        #[serde(default)]
        ask: bool,
    },
    Rclone {
        remote: String,
        root: String,
    },
    Web {
        url: String,
        user: String,
        collection: bool,
        read_only: bool,
    },
    Ftp {
        url: String,
        user: String,
    },
    // Keep an unknown connector's payload intact on edits to unrelated profiles.
    // A malformed known connector is always rejected in validate().
    #[serde(untagged)]
    Unavailable(serde_json::Value),
}

impl Storage {
    /// Only expose a fixed protocol label in tab chrome, never the URL.
    pub(super) fn protocol(&self) -> &'static str {
        let scheme = |url: &str, name: &str| {
            url.split_once(':')
                .is_some_and(|(s, _)| s.eq_ignore_ascii_case(name))
        };
        match self {
            Self::S3 { .. } => "S3",
            Self::Rclone { .. } => "RCLONE",
            Self::Web {
                collection: true, ..
            } => "WebDAV",
            Self::Web { url, .. } if scheme(url, "https") => "HTTPS",
            Self::Web { .. } => "HTTP",
            Self::Ftp { url, .. } if scheme(url, "ftp") => "FTP",
            Self::Ftp { .. } => "FTPS",
            Self::Unavailable(_) => "REMOTE",
        }
    }

    pub(super) fn title(&self) -> String {
        match self {
            Self::Unavailable(_) => label("storage.unknown"),
            Self::S3 { settings: s, .. } => format!("s3://{}/{}", s.bucket, s.prefix),
            Self::Rclone { remote, root } => format!("{remote}:{root}"),
            Self::Web { url, .. } | Self::Ftp { url, .. } => url.clone(),
        }
    }

    pub(super) fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Unavailable(raw) => match raw.get("type").and_then(serde_json::Value::as_str) {
                Some("" | "s3" | "web" | "ftp" | "rclone") | None => Err("ssh.profile.read_error"),
                _ => Ok(()),
            },
            Self::S3 { settings: s, .. } => s.validate().map_err(|_| "s3.invalid"),
            Self::Web { url, user, .. } | Self::Ftp { url, user } => {
                let address = url::Url::parse(url).map_err(|_| "web.invalid")?;
                let local = matches!(
                    address.host_str(),
                    Some("localhost" | "127.0.0.1" | "[::1]")
                );
                let scheme = match self {
                    Self::Ftp { .. } => matches!(address.scheme(), "ftp" | "ftps" | "ftpsi"),
                    _ => address.scheme() == "https" || (address.scheme() == "http" && local),
                };
                if !scheme
                    || address.host().is_none()
                    || address.password().is_some()
                    || !address.username().is_empty()
                    || address.query().is_some()
                    || address.fragment().is_some()
                    || url.contains(char::is_control)
                    || url.contains('\\')
                    || user.contains(':')
                    || user.contains(char::is_control)
                {
                    return Err(if matches!(self, Self::Ftp { .. }) {
                        "ftp.hint"
                    } else {
                        "web.invalid"
                    });
                }
                Ok(())
            }
            Self::Rclone { remote, root } => {
                if remote.is_empty()
                    || remote.starts_with('-')
                    || remote.contains(['/', ':', '\\'])
                    || remote.contains(char::is_control)
                    || root.contains(char::is_control)
                    || root.contains('\\')
                    || root.starts_with('/')
                    || root.split('/').any(|p| matches!(p, "." | ".."))
                {
                    return Err("storage.invalid_path");
                }
                Ok(())
            }
        }
    }

    pub(super) fn bookmarks(&self, id: Option<u64>, cx: &mut App) -> bookmarks::Scope {
        if let Some(id) = id
            && !matches!(self, Self::S3 { ask: true, .. })
        {
            return bookmarks::Scope::Saved(Owner::Storage {
                id,
                address: self.title(),
                identity: serde_json::to_string(self).expect("serializable storage settings"),
            });
        }
        bookmarks::Scope::new(true, cx)
    }

    pub(super) fn connect(&self, credentials: Option<Login>) -> io::Result<Location> {
        if let Some(plugin) = self.plugin() {
            itinavis_plugins::require(plugin)?;
        }
        self.validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, label(e)))?;
        match self {
            Self::Web { url, user, .. } | Self::Ftp { url, user } => {
                let password = match credentials.as_ref() {
                    Some(Login::Web(password)) => password.as_str(),
                    None if user.is_empty() => "",
                    _ => return Err(io::ErrorKind::PermissionDenied.into()),
                };
                if let Self::Web {
                    collection,
                    read_only,
                    ..
                } = self
                {
                    if !collection {
                        return itinavis_webdav::resource(url, user, password);
                    }
                    itinavis_webdav::connect(url, user, password, *read_only)
                } else {
                    itinavis_ftp::connect(url, user, password, true)
                }
            }
            Self::S3 { settings, ask } => match credentials {
                Some(Login::S3(credentials)) => settings.connect_with(credentials),
                Some(Login::Web(_)) => Err(io::ErrorKind::InvalidInput.into()),
                None if *ask => Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    label("s3.credentials.keys_needed"),
                )),
                None => settings.connect(),
            },
            Self::Rclone { remote, root } => itinavis_rclone::connect(remote, root, true),
            Self::Unavailable(_) => Err(io::ErrorKind::Unsupported.into()),
        }
    }
}
