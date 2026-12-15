//! Exact-key history, including deletion markers. All object retrievals are
//! bound to both the selected version ID and its quoted entity tag.
use crate::object::{decode_key, header, length, version};
use crate::{Client, Object, invalid, malformed, validate_etag, validate_key};
use http::{HeaderMap, Method};
use serde::Deserialize;
use std::io::{self, ErrorKind, Read};

#[derive(Debug)]
pub struct Version {
    pub object: Object,
    pub latest: bool,
    pub deleted: bool,
}

#[derive(Debug, Default)]
pub struct VersionPage {
    pub entries: Vec<Version>,
    pub next: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct List {
    is_truncated: bool,
    next_key_marker: Option<String>,
    next_version_id_marker: Option<String>,
    encoding_type: Option<String>,
    #[serde(rename = "$value", default)]
    results: Vec<HistoryItem>,
}

#[derive(Deserialize)]
enum HistoryItem {
    Version(Record),
    DeleteMarker(Record),
    #[serde(other)]
    Ignore,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Record {
    key: String,
    version_id: String,
    is_latest: bool,
    last_modified: Option<String>,
    #[serde(rename = "ETag")]
    etag: Option<String>,
    size: Option<u64>,
    storage_class: Option<String>,
}

#[derive(Deserialize)]
struct BucketVersioning {
    #[serde(rename = "Status")]
    status: Option<String>,
}

#[derive(Deserialize)]
struct Tagging {
    #[serde(rename = "TagSet")]
    set: TagSet,
}

#[derive(Deserialize)]
struct TagSet {
    #[serde(rename = "Tag", default)]
    tags: Vec<Tag>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Tag {
    key: String,
    value: String,
}

fn object_id(object: &Object) -> io::Result<&str> {
    validate_key(&object.key)?;
    validate_etag(&object.etag)?;
    object
        .version_id
        .as_deref()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid("S3 version ID missing"))
}

fn ensure_version(headers: &HeaderMap, object: &Object) -> io::Result<()> {
    if version(headers)? != object.version_id
        || header(headers, "etag")? != Some(object.etag.as_str())
    {
        return Err(malformed("S3 version or entity tag changed"));
    }
    Ok(())
}

impl Client {
    /// List only this key, even though the service only supports prefixes.
    /// The caller can stop between pages, or pass back the opaque cursor.
    pub fn versions(&self, key: &str, cursor: Option<&str>) -> io::Result<VersionPage> {
        validate_key(key)?;
        let mut query = vec![
            ("versions", ""),
            ("prefix", key),
            ("encoding-type", "url"),
            ("max-keys", "50"),
        ];
        if let Some(cursor) = cursor {
            if cursor.is_empty() {
                return Err(invalid("S3 version cursor missing"));
            }
            query.extend([("key-marker", key), ("version-id-marker", cursor)]);
        }
        let reply = self.request(Method::GET, "", &query, &[], vec![])?;
        let form = reply.form_encoded_names();
        let list: List = reply.xml(b"ListVersionsResult")?;
        let encoded = match list.encoding_type.as_deref() {
            Some("url") => true,
            None => false,
            _ => return Err(malformed("Unknown S3 version list encoding")),
        };
        let mut page = VersionPage::default();
        for row in list.results {
            let (record, deleted) = match row {
                HistoryItem::Version(obj) => (obj, false),
                HistoryItem::DeleteMarker(obj) => (obj, true),
                HistoryItem::Ignore => continue,
            };
            let name = decode_key(record.key, encoded, form)?;
            if !name.starts_with(key) {
                return Err(malformed("Version outside S3 prefix"));
            }
            if name != key {
                return Ok(page);
            }
            if record.version_id.is_empty()
                || page.entries.iter().any(|entry| {
                    entry.object.version_id.as_deref() == Some(&record.version_id)
                        || entry.latest && record.is_latest
                })
            {
                return Err(malformed("Invalid S3 version ID or current status"));
            }
            let size = if deleted {
                0
            } else {
                record
                    .size
                    .ok_or_else(|| malformed("Missing S3 version size"))?
            };
            let object = Object {
                key: name,
                size,
                modified: record
                    .last_modified
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok())
                    .map(Into::into),
                etag: record.etag.unwrap_or_default(),
                version_id: Some(record.version_id),
                storage_class: record.storage_class,
            };
            if !deleted {
                validate_etag(&object.etag)?;
            }
            page.entries.push(Version {
                object,
                latest: record.is_latest,
                deleted,
            });
        }
        if list.is_truncated {
            let marker = list
                .next_key_marker
                .ok_or_else(|| malformed("Missing S3 history key marker"))?;
            if decode_key(marker, encoded, form)? == key {
                let next = list
                    .next_version_id_marker
                    .filter(|value| !value.is_empty() && Some(value.as_str()) != cursor)
                    .ok_or_else(|| malformed("Missing or repeated S3 history cursor"))?;
                page.next = Some(next);
            }
        }
        Ok(page)
    }

    pub fn open_version(
        &self,
        object: &Object,
        limit: Option<u64>,
    ) -> io::Result<Box<dyn Read + Send>> {
        let id = object_id(object)?;
        let len = limit.map_or(object.size, |n| n.min(object.size));
        if len == 0 && object.size > 0 {
            return Ok(Box::new(io::empty()));
        }
        let mut headers = vec![("if-match", object.etag.as_str())];
        let range;
        if len < object.size {
            range = format!("bytes=0-{}", len - 1);
            headers.push(("range", &range));
        }
        let reply = self.request(
            Method::GET,
            &object.key,
            &[("versionId", id)],
            &headers,
            vec![],
        )?;
        ensure_version(&reply.headers, object)?;
        if length(&reply.headers)? != len
            || len < object.size
                && header(&reply.headers, "content-range")?
                    != Some(format!("bytes 0-{}/{}", len - 1, object.size).as_str())
        {
            return Err(malformed("Unexpected S3 version range"));
        }
        Ok(Box::new(reply.body))
    }

    /// Show only object properties, never authentication or request headers.
    pub fn version_properties(&self, object: &Object) -> io::Result<Vec<(String, String)>> {
        let headers = self.version_head(object, true).or_else(|e| {
            if matches!(
                e.kind(),
                ErrorKind::PermissionDenied | ErrorKind::Unsupported
            ) {
                self.version_head(object, false)
            } else {
                Err(e)
            }
        })?;
        let mut props = vec![];
        for (name, value) in headers.iter() {
            let key = name.as_str();
            if matches!(
                key,
                "content-type"
                    | "content-encoding"
                    | "content-disposition"
                    | "cache-control"
                    | "x-amz-server-side-encryption"
                    | "x-amz-storage-class"
                    | "x-amz-restore"
                    | "x-amz-archive-status"
                    | "x-amz-expiration"
                    | "x-amz-tagging-count"
                    | "x-amz-object-lock-mode"
                    | "x-amz-object-lock-retain-until-date"
                    | "x-amz-object-lock-legal-hold"
            ) || key.starts_with("x-amz-meta-")
                || key.starts_with("x-amz-checksum-")
            {
                props.push((
                    key.to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                ));
            }
        }
        props.sort();
        Ok(props)
    }

    fn version_head(&self, object: &Object, checksum: bool) -> io::Result<HeaderMap> {
        object_id(object)?;
        self.checked_head(object, checksum)
    }

    fn checked_head(&self, object: &Object, checksum: bool) -> io::Result<HeaderMap> {
        let query = object.version_id.as_deref().map(|id| ("versionId", id));
        let mut headers = vec![("if-match", object.etag.as_str())];
        if checksum {
            headers.push(("x-amz-checksum-mode", "ENABLED"));
        }
        let reply = self.request(
            Method::HEAD,
            &object.key,
            query.as_slice(),
            &headers,
            vec![],
        )?;
        ensure_version(&reply.headers, object)?;
        if length(&reply.headers)? != object.size {
            return Err(malformed("Unexpected S3 version size"));
        }
        Ok(reply.headers)
    }

    pub fn version_tags(&self, object: &Object) -> io::Result<Vec<(String, String)>> {
        object_id(object)?;
        self.object_tags(object)
    }

    fn object_tags(&self, object: &Object) -> io::Result<Vec<(String, String)>> {
        let mut query = vec![("tagging", "")];
        if let Some(id) = object.version_id.as_deref() {
            query.push(("versionId", id));
        }
        let reply = self.request(Method::GET, &object.key, &query, &[], vec![])?;
        if version(&reply.headers)? != object.version_id {
            return Err(malformed("S3 tags returned for a different version"));
        }
        let result: Tagging = reply.xml(b"Tagging")?;
        Ok(result
            .set
            .tags
            .into_iter()
            .map(|t| (t.key, t.value))
            .collect())
    }

    /// UploadPartCopy copies bytes only. Bind metadata and tags to the same
    /// revision and set them on the new upload before any part is committed.
    pub(crate) fn copy_headers(&self, object: &Object) -> io::Result<Vec<(String, String)>> {
        let headers = self.checked_head(object, false)?;
        let mut result = Vec::new();
        for name in headers.keys().map(|n| n.as_str()) {
            if matches!(
                name,
                "content-type"
                    | "content-encoding"
                    | "content-disposition"
                    | "content-language"
                    | "cache-control"
                    | "expires"
            ) || name.starts_with("x-amz-meta-")
            {
                let value = header(&headers, name)?.ok_or(ErrorKind::InvalidData)?;
                result.push((name.to_owned(), value.to_owned()));
            }
        }
        let tags = self.object_tags(object)?;
        if !tags.is_empty() {
            let encoded = tags
                .into_iter()
                .map(|(key, value)| {
                    format!(
                        "{}={}",
                        self.encode(&key, false),
                        self.encode(&value, false)
                    )
                })
                .collect::<Vec<_>>()
                .join("&");
            result.push(("x-amz-tagging".to_owned(), encoded));
        }
        Ok(result)
    }

    /// Restore by copying an immutable revision onto the same key. Reject
    /// suspended versioning, a missing current object or a stale review.
    pub fn restore_version(&self, old: &Object, current: &Object) -> io::Result<Object> {
        self.require_write()?;
        let id = object_id(old)?;
        let latest = object_id(current)?;
        if old.key != current.key || id == latest || id == "null" || latest == "null" {
            return Err(invalid("Choose an immutable older S3 version"));
        }
        let policy: BucketVersioning = self
            .request(Method::GET, "", &[("versioning", "")], &[], vec![])?
            .xml(b"VersioningConfiguration")?;
        if policy.status.as_deref() != Some("Enabled") {
            return Err(io::Error::new(
                ErrorKind::Unsupported,
                "Active S3 bucket versioning is required",
            ));
        }
        let now = self.head(&current.key)?.ok_or(ErrorKind::NotFound)?;
        if now.version_id != current.version_id
            || now.etag != current.etag
            || now.size != current.size
        {
            return Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "The current S3 version changed. Refresh before restoring.",
            ));
        }
        let restored = self.conditional_copy(old, &current.key, ("if-match", &current.etag))?;
        if restored
            .version_id
            .as_deref()
            .is_none_or(|v| v.is_empty() || v == "null" || v == id || v == latest)
        {
            return Err(malformed(
                "S3 did not confirm a new version. Refresh before retrying.",
            ));
        }
        Ok(restored)
    }
}
