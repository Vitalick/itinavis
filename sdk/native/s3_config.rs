//! Offline profile validation and account metadata shared by the host and provider.
use crate::abi;
use http::Uri;
use itinavis_plugins::{Plugin, dispatch_bytes};
use serde::{Deserialize, Serialize};
use std::{io, net::IpAddr, time::Duration};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// An endpoint without a bucket or a path. Empty selects regional AWS S3.
/// Only loopback endpoints may use unencrypted HTTP.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub path_style: bool,
    pub read_only: bool,
    pub timeout: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            region: "us-east-1".into(),
            bucket: String::new(),
            path_style: false,
            read_only: false,
            timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
pub struct Bucket {
    pub name: String,
    #[serde(rename = "BucketRegion")]
    pub region: Option<String>,
    pub creation_date: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct BucketPage {
    pub entries: Vec<Bucket>,
    pub next: Option<String>,
}

impl Config {
    pub fn validate_account(&self) -> io::Result<()> {
        self.validate_profile(true)
    }

    /// Validate addressing and transport policy without reading credentials or performing I/O.
    pub fn validate(&self) -> io::Result<()> {
        self.validate_profile(false)
    }

    fn validate_profile(&self, account: bool) -> io::Result<()> {
        let result = if itinavis_plugins::enabled(Plugin::S3) {
            endpoint(self, account)
        } else {
            // Catalogs must remain readable after a provider is uninstalled.
            origin(self, account, |op, input| {
                Ok(abi::standard_addressing(op, input))
            })
        };
        result.map(|_| ())
    }
}

pub(crate) fn endpoint(cfg: &Config, account: bool) -> io::Result<String> {
    origin(cfg, account, |op, input| {
        dispatch_bytes(Plugin::S3, op, input)
    })
}

fn origin(
    cfg: &Config,
    account: bool,
    policy: impl Fn(u32, &[u8]) -> io::Result<u64>,
) -> io::Result<String> {
    let suffix = match policy(abi::REGION, cfg.region.as_bytes())? {
        abi::GLOBAL => "amazonaws.com",
        abi::CHINA => "amazonaws.com.cn",
        _ => return Err(invalid("Invalid S3 bucket or region")),
    };
    let dns_bucket = if account {
        false
    } else {
        match policy(abi::BUCKET, cfg.bucket.as_bytes())? {
            abi::DNS_COMPATIBLE => true,
            abi::PATH_ONLY => false,
            _ => return Err(invalid("Invalid S3 bucket or region")),
        }
    };
    if cfg.timeout.is_zero() || cfg.timeout > Duration::from_secs(86_400) {
        return Err(invalid("Invalid S3 timeout"));
    }
    let raw = if cfg.endpoint.is_empty() {
        format!("https://s3.{}.{suffix}", cfg.region)
    } else {
        cfg.endpoint.clone()
    };
    let uri = raw
        .parse::<Uri>()
        .map_err(|_| invalid("Invalid S3 endpoint"))?;
    let scheme = uri
        .scheme_str()
        .ok_or_else(|| invalid("Missing S3 endpoint scheme"))?;
    let host = uri
        .host()
        .ok_or_else(|| invalid("Missing S3 endpoint host"))?;
    let authority = uri
        .authority()
        .ok_or_else(|| invalid("Missing S3 endpoint authority"))?;
    let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
    let local = host.eq_ignore_ascii_case("localhost") || ip.is_some_and(|p| p.is_loopback());
    if host.is_empty()
        || raw.contains(['@', '#', '?', '\\'])
        || uri.path() != "/"
        || !matches!(scheme, "http" | "https")
        || (scheme == "http" && !local)
        || (authority.as_str().len() > host.len() && uri.port_u16().is_none())
    {
        return Err(invalid(
            "Expected an HTTPS S3 origin without user, path, query or fragment",
        ));
    }
    if account {
        Ok(format!("{scheme}://{authority}/"))
    } else if cfg.path_style {
        Ok(format!("{scheme}://{authority}/{}/", cfg.bucket))
    } else if ip.is_some() || !dns_bucket {
        Err(invalid(
            "Use path-style addressing for this S3 endpoint or bucket",
        ))
    } else {
        Ok(format!("{scheme}://{}.{authority}/", cfg.bucket))
    }
}
