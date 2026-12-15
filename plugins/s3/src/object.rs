use crate::transport::Reply;
use crate::{Client, Object, Page, invalid, malformed, validate_etag, validate_key};
use http::{HeaderMap, Method};
use quick_xml::events::Event;
use serde::Deserialize;
use std::io::{self, ErrorKind, Read};
use std::time::SystemTime;

impl Reply {
    // MinIO uses application/x-www-form-urlencoded in XML name fields.
    // Tokens and version IDs must never be decoded this way.
    pub(crate) fn form_encoded_names(&self) -> bool {
        self.headers
            .get("server")
            .is_some_and(|s| s.as_bytes().eq_ignore_ascii_case(b"MinIO"))
    }

    pub(crate) fn xml<T: serde::de::DeserializeOwned>(self, root: &[u8]) -> io::Result<T> {
        parse_xml(&self.text()?, root)
    }
}

/// A successful HTTP status does not mean S3 actually committed the operation.
/// Reject embedded errors, extra roots and incomplete XML before deserializing.
fn parse_xml<T: serde::de::DeserializeOwned>(data: &[u8], root: &[u8]) -> io::Result<T> {
    let mut reader = quick_xml::Reader::from_reader(data);
    let mut started = false;
    let mut depth = 0usize;
    loop {
        match reader
            .read_event()
            .map_err(|_| malformed("Malformed S3 response"))?
        {
            Event::Start(ref start) | Event::Empty(ref start)
                if start.local_name().as_ref() == b"Error" =>
            {
                return Err(malformed("S3 operation reported an embedded error"));
            }
            Event::Start(start) => {
                if depth == 0 {
                    if started || start.local_name().as_ref() != root {
                        return Err(malformed("Unexpected S3 XML root"));
                    }
                    started = true;
                }
                depth += 1;
                if depth > 64 {
                    return Err(malformed("Excessive S3 XML nesting"));
                }
            }
            Event::End(_) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| malformed("Unexpected S3 end tag"))?
            }
            Event::Text(text)
                if depth == 0 && text.as_ref().iter().all(u8::is_ascii_whitespace) => {}
            Event::Decl(_) if !started => {}
            Event::Comment(_) => {}
            Event::Eof if started && depth == 0 => break,
            Event::Eof | Event::DocType(_) => return Err(malformed("Bad S3 XML document")),
            _ if depth == 0 => return Err(malformed("Unexpected S3 XML data")),
            _ => {}
        }
    }
    quick_xml::de::from_reader(data).map_err(|_| malformed("Invalid S3 result fields"))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListResult {
    name: Option<String>,
    prefix: Option<String>,
    delimiter: Option<String>,
    continuation_token: Option<String>,
    start_after: Option<String>,
    #[serde(default)]
    contents: Vec<Contents>,
    #[serde(default)]
    common_prefixes: Vec<Prefix>,
    is_truncated: bool,
    next_continuation_token: Option<String>,
    encoding_type: Option<String>,
    key_count: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Contents {
    key: String,
    size: u64,
    #[serde(rename = "ETag", default)]
    etag: String,
    last_modified: Option<String>,
    storage_class: Option<String>,
}

#[derive(Deserialize)]
struct Prefix {
    #[serde(rename = "Prefix")]
    prefix: String,
}

pub(crate) fn decode_key(raw: String, encoded: bool, form: bool) -> io::Result<String> {
    if !encoded {
        return Ok(raw);
    }
    let raw = if form && raw.contains('+') {
        raw.replace('+', " ")
    } else {
        raw
    };
    for (i, _) in raw.match_indices('%') {
        if raw
            .as_bytes()
            .get(i + 1..i + 3)
            .is_none_or(|digits| !digits.iter().all(u8::is_ascii_hexdigit))
        {
            return Err(malformed("Invalid S3 key escape"));
        }
    }
    percent_encoding::percent_decode_str(&raw)
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|_| malformed("Non-UTF-8 S3 key"))
}

impl ListResult {
    fn page(
        self,
        bucket: &str,
        prefix: &str,
        recursive: bool,
        token: Option<&str>,
        form: bool,
    ) -> io::Result<Page> {
        let count = self.contents.len() + self.common_prefixes.len();
        if count > 1000 || self.key_count.is_some_and(|n| n != count) {
            return Err(malformed("Unexpected S3 entry count"));
        }
        let next = self.next_continuation_token;
        if self.is_truncated != next.is_some()
            || next
                .as_ref()
                .is_some_and(|t| t.is_empty() || Some(t.as_str()) == token)
        {
            return Err(malformed("Invalid S3 continuation token"));
        }
        let encoded = match self.encoding_type.as_deref() {
            Some("url") => true,
            None => false,
            _ => return Err(malformed("Unknown S3 key encoding")),
        };
        // Compatible servers can omit the request echoes. When present they
        // must describe this page, even when it contains no keys to validate.
        // A stale empty page must never become the source of a mirror delete.
        if self.name.is_some_and(|name| name != bucket)
            || self.start_after.is_some_and(|s| !s.is_empty())
            || self
                .continuation_token
                .is_some_and(|s| s != token.unwrap_or_default())
        {
            return Err(malformed("Unexpected S3 listing scope"));
        }
        if let Some(reflected) = self.prefix
            && decode_key(reflected, encoded, form)? != prefix
        {
            return Err(malformed("Unexpected S3 listing prefix"));
        }
        if let Some(delimiter) = self.delimiter
            && decode_key(delimiter, encoded, form)? != if recursive { "" } else { "/" }
        {
            return Err(malformed("Unexpected S3 listing delimiter"));
        }
        let mut page = Page {
            next,
            ..Page::default()
        };
        for item in self.contents {
            let key = decode_key(item.key, encoded, form)?;
            if key.is_empty()
                || key.len() > 1024
                || !key.starts_with(prefix)
                || (!recursive && key[prefix.len()..].contains('/'))
            {
                return Err(malformed("Object outside S3 listing"));
            }
            let modified = item
                .last_modified
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok())
                .map(SystemTime::from);
            page.objects.push(Object {
                key,
                size: item.size,
                modified,
                etag: item.etag,
                version_id: None,
                storage_class: item.storage_class,
            });
        }
        for item in self.common_prefixes {
            let path = decode_key(item.prefix, encoded, form)?;
            if recursive
                || path.len() > 1024
                || !path.starts_with(prefix)
                || path[prefix.len()..]
                    .strip_suffix('/')
                    .is_none_or(|name| name.contains('/'))
            {
                return Err(malformed("Prefix outside S3 listing"));
            }
            page.prefixes.push(path);
        }
        Ok(page)
    }
}

pub(crate) fn header<'a>(headers: &'a HeaderMap, name: &str) -> io::Result<Option<&'a str>> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed("Ambiguous S3 header"));
    }
    first
        .map(|v| v.to_str().map_err(|_| malformed("Invalid S3 header")))
        .transpose()
}

pub(crate) fn version(headers: &HeaderMap) -> io::Result<Option<String>> {
    Ok(header(headers, "x-amz-version-id")?.map(str::to_owned))
}

pub(crate) fn length(headers: &HeaderMap) -> io::Result<u64> {
    header(headers, "content-length")?
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| malformed("S3 response length missing"))
}

impl Client {
    /// Fetch at most one page. For a folder, include the trailing slash.
    pub fn list(&self, prefix: &str, recursive: bool, token: Option<&str>) -> io::Result<Page> {
        if prefix.len() > 1024 || token == Some("") {
            return Err(invalid("Invalid S3 prefix or token"));
        }
        let mut query = vec![
            ("list-type", "2"),
            ("encoding-type", "url"),
            ("prefix", prefix),
        ];
        if !recursive {
            query.push(("delimiter", "/"));
        }
        if let Some(token) = token {
            query.push(("continuation-token", token));
        }
        let reply = self.request(Method::GET, "", &query, &[], vec![])?;
        let form = reply.form_encoded_names();
        let list: ListResult = reply.xml(b"ListBucketResult")?;
        list.page(self.bucket(), prefix, recursive, token, form)
    }

    pub fn head(&self, key: &str) -> io::Result<Option<Object>> {
        validate_key(key)?;
        let reply = match self.request(Method::HEAD, key, &[], &[], vec![]) {
            Ok(reply) => reply,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let headers = &reply.headers;
        let modified = header(headers, "last-modified")?
            .and_then(|s| chrono::DateTime::parse_from_rfc2822(s).ok())
            .map(SystemTime::from);
        Ok(Some(Object {
            key: key.into(),
            size: length(headers)?,
            modified,
            etag: header(headers, "etag")?.unwrap_or_default().into(),
            version_id: version(headers)?,
            storage_class: header(headers, "x-amz-storage-class")?.map(str::to_owned),
        }))
    }

    pub fn open(&self, key: &str) -> io::Result<Box<dyn Read + Send>> {
        validate_key(key)?;
        let reply = self.request(Method::GET, key, &[], &[], vec![])?;
        Ok(Box::new(reply.body))
    }

    pub fn open_if_match(&self, key: &str, etag: &str) -> io::Result<Box<dyn Read + Send>> {
        validate_key(key)?;
        validate_etag(etag)?;
        let reply = self.request(Method::GET, key, &[], &[("if-match", etag)], vec![])?;
        if header(&reply.headers, "etag")? != Some(etag) {
            return Err(malformed("S3 object changed"));
        }
        Ok(Box::new(reply.body))
    }

    /// Requests an exact inclusive range, allowing clipping at the end of the object.
    pub fn range(&self, key: &str, offset: u64, len: u64) -> io::Result<Box<dyn Read + Send>> {
        validate_key(key)?;
        if len == 0 {
            return Ok(Box::new(io::empty()));
        }
        let end = offset
            .checked_add(len - 1)
            .ok_or_else(|| invalid("S3 range overflow"))?;
        let reply = self.request(
            Method::GET,
            key,
            &[],
            &[("range", &format!("bytes={offset}-{end}"))],
            vec![],
        )?;
        let (bounds, total) = header(&reply.headers, "content-range")?
            .and_then(|s| s.strip_prefix("bytes "))
            .and_then(|s| s.split_once('/'))
            .ok_or_else(|| malformed("Missing S3 range"))?;
        let total: u64 = total
            .parse()
            .map_err(|_| malformed("Invalid S3 range total"))?;
        if total <= offset {
            return Err(malformed("S3 range beyond EOF"));
        }
        let end = end.min(total - 1);
        if bounds != format!("{offset}-{end}") || length(&reply.headers)? != end - offset + 1 {
            return Err(malformed("Unexpected S3 range response"));
        }
        Ok(Box::new(reply.body))
    }
}
