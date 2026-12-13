//! Mount object stores in the same panels used for local and SSH files.
mod keys;
mod s3;
use itinavis_files::Location;
pub use itinavis_s3::{BucketBrowser, Credentials};
use itinavis_s3::{Client, Config};
use serde::{Deserialize, Serialize};
use std::io;
use std::sync::Arc;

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
        let mut prefix = self.prefix.clone();
        if !prefix.is_empty() && !prefix.ends_with('/') {
            prefix.push('/');
        }
        if prefix.len() > 1024 || prefix.contains('\0') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let config = self.config();
        let namespace = format!(
            "s3:{}:{}",
            self.endpoint.trim_end_matches('/').to_ascii_lowercase(),
            self.bucket
        );
        let source = s3::Mount {
            read_only: config.read_only,
            client: Client::new(config, credentials)?,
            bucket: self.bucket.clone(),
            namespace,
            prefix,
        };
        Ok(Location {
            source: Arc::new(source),
            path: "/".into(),
        })
    }
}
