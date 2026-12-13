//! Conditional publication and server-side copying.
use crate::object::{header, version};
use crate::transport::{Reply, encode};
use crate::{Client, Object, invalid, malformed, validate_etag, validate_key};
use http::Method;
use serde::Deserialize;
use std::io::{self, ErrorKind, Read};

const PART_SIZE: usize = 8 * 1024 * 1024;
const MAX_PARTS: usize = 10_000;
const COPY_LIMIT: u64 = 5 * 1024 * 1024 * 1024;

#[derive(Deserialize)]
struct Initiated {
    #[serde(rename = "UploadId")]
    id: String,
}

#[derive(Deserialize)]
struct Acknowledged {
    #[serde(rename = "ETag")]
    etag: String,
}

impl Reply {
    fn confirmed_tag(self) -> io::Result<String> {
        let etag = header(&self.headers, "etag")?
            .unwrap_or_default()
            .to_owned();
        self.empty()?;
        validate_etag(&etag).map_err(|_| malformed("Upload missing a valid S3 entity tag"))?;
        Ok(etag)
    }

    fn published(self, key: &str, size: u64, root: Option<&[u8]>) -> io::Result<Object> {
        let version_id = version(&self.headers)?;
        let etag = if let Some(root) = root {
            self.xml::<Acknowledged>(root)?.etag
        } else {
            self.confirmed_tag()?
        };
        validate_etag(&etag)
            .map_err(|_| malformed("S3 did not confirm the published entity tag"))?;
        Ok(Object {
            key: key.to_owned(),
            size,
            etag,
            version_id,
            ..Object::default()
        })
    }
}

/// A worker holds only one part plus one byte of look-ahead. An EOF is
/// established before the last request, including at the single-PUT boundary.
fn chunk(
    input: &mut dyn Read,
    limit: usize,
    first: Option<u8>,
) -> io::Result<(Vec<u8>, Option<u8>)> {
    let mut bytes = Vec::new();
    if let Some(first) = first {
        bytes.push(first)
    }
    let mut scratch = [0; 65536];
    while bytes.len() <= limit {
        let want = scratch.len().min(limit + 1 - bytes.len());
        let n = input.read(&mut scratch[..want])?;
        if n == 0 {
            return Ok((bytes, None));
        }
        bytes.try_reserve(n).map_err(io::Error::other)?;
        bytes.extend_from_slice(&scratch[..n]);
    }
    let tail = bytes.pop();
    Ok((bytes, tail))
}

impl Client {
    pub fn write_new(&self, key: &str, input: &mut dyn Read) -> io::Result<Object> {
        self.publish(key, ("if-none-match", "*"), input)
    }

    /// The caller must pass the quoted tag of the approved destination.
    pub fn replace(&self, key: &str, etag: &str, input: &mut dyn Read) -> io::Result<Object> {
        validate_etag(etag)?;
        self.publish(key, ("if-match", etag), input)
    }

    fn publish(
        &self,
        key: &str,
        condition: (&str, &str),
        input: &mut dyn Read,
    ) -> io::Result<Object> {
        self.require_write()?;
        validate_key(key)?;
        let (first, tail) = chunk(input, PART_SIZE, None)?;
        if tail.is_none() {
            let size = first.len() as u64;
            return self
                .request(Method::PUT, key, &[], &[condition], first)?
                .published(key, size, None);
        }
        self.multipart(key, condition, &[], |id, parts| {
            let (mut bytes, mut rest) = (first, tail);
            let mut size = 0u64;
            loop {
                let number = parts.len() + 1;
                size += bytes.len() as u64;
                let query = [("uploadId", id), ("partNumber", &number.to_string())];
                parts.push(
                    self.request(Method::PUT, key, &query, &[], bytes)?
                        .confirmed_tag()?,
                );
                if rest.is_none() {
                    return Ok(size);
                }
                if number == MAX_PARTS {
                    return Err(invalid("S3 upload exceeds part limit"));
                }
                // Increase part size for very large streams without buffering the object.
                (bytes, rest) = chunk(input, PART_SIZE << (number / 1000).min(3), rest)?;
            }
        })
    }

    /// Server-side copy in this bucket. The source remains untouched, even
    /// on success. Callers must verify the destination before a move.
    pub fn copy_new(&self, source: &Object, target: &str) -> io::Result<Object> {
        if source.key == target {
            return Err(invalid("Cannot copy an S3 key onto itself"));
        }
        self.conditional_copy(source, target, ("if-none-match", "*"))
    }

    pub(crate) fn conditional_copy(
        &self,
        source: &Object,
        target: &str,
        condition: (&str, &str),
    ) -> io::Result<Object> {
        self.require_write()?;
        validate_key(&source.key)?;
        validate_etag(&source.etag)?;
        validate_key(target)?;
        let mut path = format!("{}/{}", self.bucket(), encode(&source.key, true));
        if let Some(version) = &source.version_id {
            path.push_str("?versionId=");
            path.push_str(&encode(version, false));
        }
        let copy = ("x-amz-copy-source", path.as_str());
        let checked = ("x-amz-copy-source-if-match", source.etag.as_str());
        let metadata = self.copy_headers(source)?;
        let mut headers: Vec<_> = metadata
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        // Some S3 implementations silently ignore destination conditions on
        // CopyObject. Publish copied parts through a conditional completion,
        // including a single part for small files. A separate HEAD cannot
        // protect against another writer between the check and the commit.
        if source.size == 0 {
            // copy_headers has verified both the ETag and the zero length.
            headers.push(condition);
            return self
                .request(Method::PUT, target, &[], &headers, vec![])?
                .published(target, 0, None);
        }
        self.multipart(target, condition, &headers, |id, parts| {
            let part_size = source.size.div_ceil(MAX_PARTS as u64).max(64 * 1024 * 1024);
            if part_size > COPY_LIMIT {
                return Err(invalid("S3 object exceeds copy limit"));
            }
            let mut start = 0;
            while start < source.size {
                let end = (start + part_size).min(source.size);
                let bytes = format!("bytes={start}-{}", end - 1);
                let query = [
                    ("uploadId", id),
                    ("partNumber", &(parts.len() + 1).to_string()),
                ];
                let mut headers = vec![copy, checked];
                if start != 0 || end != source.size {
                    headers.push(("x-amz-copy-source-range", &bytes));
                }
                let reply = self.request(Method::PUT, target, &query, &headers, vec![])?;
                let tag = reply.xml::<Acknowledged>(b"CopyPartResult")?.etag;
                validate_etag(&tag)?;
                parts.push(tag);
                start = end;
            }
            Ok(source.size)
        })
    }

    fn multipart(
        &self,
        key: &str,
        condition: (&str, &str),
        metadata: &[(&str, &str)],
        transfer: impl FnOnce(&str, &mut Vec<String>) -> io::Result<u64>,
    ) -> io::Result<Object> {
        let id = self
            .request(Method::POST, key, &[("uploads", "")], metadata, vec![])?
            .xml::<Initiated>(b"InitiateMultipartUploadResult")?
            .id;
        if id.is_empty() || id.len() > 8192 {
            return Err(malformed("Missing S3 upload ID"));
        }
        let query = [("uploadId", id.as_str())];
        let result = (|| {
            let mut parts = Vec::new();
            let size = transfer(&id, &mut parts)?;
            let mut xml = String::from("<CompleteMultipartUpload>");
            for (i, etag) in parts.iter().enumerate() {
                xml.push_str(&format!(
                    "<Part><PartNumber>{}</PartNumber><ETag>{}</ETag></Part>",
                    i + 1,
                    quick_xml::escape::escape(etag)
                ));
            }
            xml.push_str("</CompleteMultipartUpload>");
            self.request(
                Method::POST,
                key,
                &query,
                &[condition, ("content-type", "application/xml")],
                xml.into_bytes(),
            )?
            .published(key, size, Some(b"CompleteMultipartUploadResult"))
        })();
        if let Err(failure) = result {
            // An unconfirmed completion may already have published an object.
            // Only abort this upload ID. Never delete or overwrite the key.
            match self
                .request(Method::DELETE, key, &query, &[], vec![])
                .and_then(Reply::empty)
            {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => {
                    return Err(io::Error::new(
                        failure.kind(),
                        "S3 upload failed and multipart cleanup is unconfirmed",
                    ));
                }
            }
            return Err(failure);
        }
        result
    }

    /// Conditional deletion of the current object only. A versioned bucket
    /// may create a delete marker. No historical versions are purged.
    pub fn delete(&self, key: &str, etag: &str) -> io::Result<()> {
        self.delete_checked(key, etag, None)
    }

    /// Also compare the version ID even if two successive revisions have equal bytes.
    pub fn delete_revision(&self, expected: &Object) -> io::Result<()> {
        self.delete_checked(&expected.key, &expected.etag, Some(expected))
    }

    fn delete_checked(&self, key: &str, etag: &str, expected: Option<&Object>) -> io::Result<()> {
        self.require_write()?;
        validate_key(key)?;
        validate_etag(etag)?;
        // Some compatible servers ignore If-Match for DELETE. Recheck the
        // current revision immediately before sending it. This narrows the
        // race but cannot provide atomicity on a server ignoring the header.
        let current = self.head(key)?.ok_or(ErrorKind::NotFound)?;
        if current.etag != etag
            || expected
                .is_some_and(|o| o.version_id != current.version_id || o.size != current.size)
        {
            return Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "S3 object changed before deletion",
            ));
        }
        self.request(Method::DELETE, key, &[], &[("if-match", etag)], vec![])?
            .empty()
    }
}
