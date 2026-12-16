//! Host-side S3 profiles and opaque handles. The S3 provider owns credentials
//! and signs requests. The network service owns its HTTP connection pool.
#[path = "../../../sdk/native/s3.rs"]
pub mod abi;
#[path = "../../../sdk/native/s3_config.rs"]
mod config;
pub use config::{Bucket, BucketPage, Config};
#[path = "../../../sdk/native/s3_wire.rs"]
mod wire;
use itinavis_files::Location;
use itinavis_fs_sdk::{Client, Handle};
use itinavis_plugins::{self as host, Plugin};
use serde::{Deserialize, Serialize};
use std::{io, sync::Arc};
use wire::Command;
use zeroize::Zeroizing;

fn provider() -> io::Result<Client> {
    itinavis_network_tls::install();
    Client::new(Plugin::S3)
}

#[derive(Clone)]
pub struct Credentials(Option<Arc<Handle>>);

impl std::fmt::Debug for Credentials {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Credentials([redacted])")
    }
}

impl Credentials {
    pub fn anonymous() -> Self {
        Self(None)
    }
    pub fn new(access: &str, secret: &str, token: Option<&str>) -> io::Result<Self> {
        Self::create(Command::New {
            access: Zeroizing::new(access.into()),
            secret: Zeroizing::new(secret.into()),
            token: token.map(|t| Zeroizing::new(t.into())),
        })
    }
    fn create(command: Command) -> io::Result<Self> {
        Ok(Self(Some(Arc::new(provider()?.create(None, command)?))))
    }
    pub fn from_env() -> io::Result<Self> {
        Self::create(Command::Environment)
    }
    pub fn profile(name: &str) -> io::Result<Self> {
        Self::create(Command::Profile(name.into()))
    }
    pub fn profile_names() -> io::Result<Vec<String>> {
        provider()?.request(None, Command::ProfileNames)
    }
}

#[derive(Clone)]
pub struct BucketBrowser(Arc<Handle>);

impl BucketBrowser {
    pub fn new(config: Config, credentials: Credentials) -> io::Result<Self> {
        Ok(Self(Arc::new(provider()?.create(
            credentials.0.as_deref(),
            Command::Browse(config),
        )?)))
    }
    pub fn list(&self, cursor: Option<&str>) -> io::Result<BucketPage> {
        provider()?.request(Some(&self.0), Command::List(cursor.map(Into::into)))
    }
}

/// Connection settings only. Inline access keys and tokens never enter this type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct S3Profile {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub path_style: bool,
    pub read_only: bool,
    pub profile: String,
    pub anonymous: bool,
}

impl S3Profile {
    pub fn validate_account(&self) -> io::Result<()> {
        self.config().validate_account()
    }

    fn config(&self) -> Config {
        Config {
            endpoint: self.endpoint.clone(),
            bucket: self.bucket.clone(),
            region: if self.region.is_empty() {
                "us-east-1".to_owned()
            } else {
                self.region.clone()
            },
            read_only: self.read_only || self.anonymous,
            path_style: self.path_style,
            ..Default::default()
        }
    }

    pub fn validate(&self) -> io::Result<()> {
        if self.prefix.len() > 1024
            || self.prefix.contains('\0')
            || self.profile.contains(char::is_control)
            || self.profile.contains(['[', ']'])
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.config().validate()
    }

    pub fn connect(&self) -> io::Result<Location> {
        self.validate()?;
        self.connect_with(self.credentials()?)
    }

    fn credentials(&self) -> io::Result<Credentials> {
        if self.anonymous {
            Ok(Credentials::anonymous())
        } else if self.profile.is_empty() {
            Credentials::from_env()
        } else {
            Credentials::profile(&self.profile)
        }
    }

    pub fn bucket_browser(&self, credentials: Option<Credentials>) -> io::Result<BucketBrowser> {
        let credentials = credentials.map_or_else(|| self.credentials(), Ok)?;
        BucketBrowser::new(self.config(), credentials)
    }

    pub fn connect_with(&self, credentials: Credentials) -> io::Result<Location> {
        provider()?
            .create(
                credentials.0.as_deref(),
                Command::Connect(self.config(), self.prefix.clone()),
            )?
            .into_location()
    }
}
