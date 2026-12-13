//! Explicit account-level listing. This client cannot perform object operations.
use crate::{Client, Config, Credentials, invalid, malformed};
use http::Method;
use serde::Deserialize;
use std::io;

#[derive(Clone)]
pub struct BucketBrowser(Client);

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
pub struct Bucket {
    pub name: String,
    #[serde(rename = "BucketRegion")]
    pub region: Option<String>,
    pub creation_date: Option<String>,
}

pub struct BucketPage {
    pub entries: Vec<Bucket>,
    pub next: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct List {
    buckets: Buckets,
    continuation_token: Option<String>,
}

#[derive(Deserialize)]
struct Buckets {
    #[serde(rename = "Bucket", default)]
    entries: Vec<Bucket>,
}

impl BucketBrowser {
    pub fn new(mut config: Config, credentials: Credentials) -> io::Result<Self> {
        if credentials.is_anonymous() {
            return Err(invalid("S3 account access requires credentials"));
        }
        config.read_only = true;
        config.bucket.clear();
        Ok(Self(Client::build(config, credentials, true)?))
    }

    /// The region and bucket filters are applied by the caller to the loaded
    /// pages. This lets users select a bucket outside the initial region.
    pub fn list(&self, cursor: Option<&str>) -> io::Result<BucketPage> {
        let mut query = vec![("max-buckets", "200")];
        if let Some(token) = cursor {
            if token.is_empty() || token.len() > 1024 {
                return Err(invalid("Invalid S3 bucket cursor"));
            }
            query.push(("continuation-token", token));
        }
        let list: List = self
            .0
            .request(Method::GET, "", &query, &[], vec![])?
            .xml(b"ListAllMyBucketsResult")?;
        let entries = list.buckets.entries;
        if entries.iter().any(|b| {
            b.name.is_empty()
                || b.name.len() > 255
                || b.name.split('.').any(str::is_empty)
                || !b
                    .name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
                || b.region.as_deref().is_some_and(|s| {
                    s.len() > 63 || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })
        }) {
            return Err(malformed("Invalid S3 bucket list"));
        }
        if list
            .continuation_token
            .as_deref()
            .is_some_and(|v| v.is_empty() || v.len() > 1024 || Some(v) == cursor)
        {
            return Err(malformed("Invalid or repeated S3 bucket cursor"));
        }
        Ok(BucketPage {
            entries,
            next: list.continuation_token,
        })
    }
}
