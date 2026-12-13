use itinavis_files::{Entry, Kind, Location};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use url::{Host, Url};

const PATH: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub(super) struct Address {
    pub path: String,
    pub uri: Option<String>,
}

impl Address {
    pub(super) fn for_item(folder: &Location, entry: &Entry) -> Self {
        let path = &entry.path;
        if !folder.source.is_remote() {
            return Self {
                path: path.display().to_string(),
                uri: Url::from_file_path(path).ok().map(String::from),
            };
        }
        let source = &folder.source;
        let display = source.display_path(path);
        if source.virtual_directories()
            && let Some(address) = object(&display, entry.kind == Kind::Folder)
        {
            return address;
        }
        let path = source
            .storage_path(path)
            .to_string_lossy()
            .replace('\\', "/");
        let uri = if display.starts_with(['/', '\\']) {
            source
                .transfer_endpoint()
                .and_then(|(host, port)| sftp(host, port, &path))
        } else {
            public_url(&display)
        };
        Self { path, uri }
    }
}

// The S3 driver returns a raw key, including literal '?' and '#' characters.
// Parsing it as a URL first would discard part of the key and normalize "..".
fn object(display: &str, prefix: bool) -> Option<Address> {
    let (bucket, key) = display.strip_prefix("s3://")?.split_once('/')?;
    if bucket.is_empty()
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    {
        return None;
    }
    let mut path = format!("/{key}");
    if prefix && !path.ends_with('/') {
        path.push('/');
    }
    let uri = format!("s3://{bucket}{}", utf8_percent_encode(&path, PATH));
    Some(Address {
        path,
        uri: Some(uri),
    })
}

fn public_url(display: &str) -> Option<String> {
    let mut url = Url::parse(display).ok()?;
    if !matches!(url.scheme(), "http" | "https" | "ftp" | "ftps" | "sftp") || !url.has_host() {
        return None;
    }
    url.set_password(None).ok()?;
    url.set_username("").ok()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

fn sftp(host: &str, port: u16, path: &str) -> Option<String> {
    if port == 0 || !path.starts_with('/') {
        return None;
    }
    let host = match host.parse::<std::net::Ipv6Addr>() {
        Ok(address) => Host::Ipv6(address),
        Err(_) => Host::parse(host).ok()?,
    };
    let port = if port == 22 {
        String::new()
    } else {
        format!(":{port}")
    };
    Some(format!(
        "sftp://{host}{port}{}",
        utf8_percent_encode(path, PATH)
    ))
}

#[cfg(test)]
mod tests {
    use super::{object, public_url, sftp};

    #[test]
    fn copied_urls_exclude_credentials_and_signatures() {
        assert_eq!(
            public_url("https://user:p%40ss@example.org:8443/a%20b?sig=secret#fragment").as_deref(),
            Some("https://example.org:8443/a%20b")
        );
        assert_eq!(
            public_url("ftp://alice@server/path").as_deref(),
            Some("ftp://server/path")
        );
        assert_eq!(public_url("custom:bucket/secret"), None);
        assert_eq!(sftp("user:secret@host", 22, "/a"), None);
        assert_eq!(
            sftp("::1", 2222, "/a b#%").as_deref(),
            Some("sftp://[::1]:2222/a%20b%23%25")
        );
        assert_eq!(
            sftp("host", 22, "/ф").as_deref(),
            Some("sftp://host/%D1%84")
        );
    }

    #[test]
    fn object_keys_are_data_and_not_url_parameters() {
        let address = object("s3://bucket/a//b %?x#1", false).unwrap();
        assert_eq!(address.path, "/a//b %?x#1");
        assert_eq!(
            address.uri.as_deref(),
            Some("s3://bucket/a//b%20%25%3Fx%231")
        );
        assert_eq!(
            object("s3://bucket/a", true).unwrap().uri.as_deref(),
            Some("s3://bucket/a/")
        );
        assert!(object("s3://user:pass@bucket/a", false).is_none());
    }
}
