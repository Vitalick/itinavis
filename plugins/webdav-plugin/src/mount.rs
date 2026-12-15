use super::{
    wire::{Reader, Transport, body, invalid, malformed, stage},
    xml,
};
use http::{Response, StatusCode};
use hyper::body::Incoming;
use itinavis_files::{Entry, FileSource, Kind, Location, Publication, child_path};
use percent_encoding::percent_decode_str;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{self, ErrorKind, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use url::{Host, Url};

struct Mount {
    transport: Transport,
    base: Url,
    endpoint: String,
    prefix: PathBuf,
    file: Option<PathBuf>,
    read_only: bool,
}

fn segments(raw: &str) -> io::Result<PathBuf> {
    let mut result = PathBuf::from("/");
    if raw.is_empty() || raw == "/" {
        return Ok(result);
    }
    let path = raw.strip_prefix('/').ok_or_else(invalid)?;
    for item in path.strip_suffix('/').unwrap_or(path).split('/') {
        let bytes = item.as_bytes();
        for (i, c) in bytes.iter().enumerate() {
            if *c == b'%'
                && !bytes
                    .get(i + 1..i + 3)
                    .is_some_and(|p| p.iter().all(u8::is_ascii_hexdigit))
            {
                return Err(invalid());
            }
        }
        let name = percent_decode_str(item)
            .decode_utf8()
            .map_err(|_| invalid())?;
        if name.contains(['/', '\\']) || name.chars().any(char::is_control) {
            return Err(invalid());
        }
        result = child_path(&result, name.as_ref().as_ref())?;
    }
    Ok(result)
}

fn parse(raw: &str) -> io::Result<(Url, PathBuf)> {
    if raw.contains(['?', '#', '\\']) || raw.chars().any(char::is_control) || raw.trim() != raw {
        return Err(invalid());
    }
    let (_, rest) = raw.split_once("://").ok_or_else(invalid)?;
    let cut = rest.find('/').unwrap_or(rest.len());
    if cut == 0 || rest[..cut].contains('@') {
        return Err(invalid());
    }
    let path = segments(&rest[cut..])?;
    let url = Url::parse(raw).map_err(|_| invalid())?;
    if url.scheme() != "https"
        && !(url.scheme() == "http"
            && match url.host() {
                Some(Host::Ipv4(ip)) => ip.is_loopback(),
                Some(Host::Ipv6(ip)) => ip.is_loopback(),
                Some(Host::Domain("localhost")) => true,
                _ => false,
            })
    {
        return Err(invalid());
    }
    if segments(url.path())? != path {
        return Err(invalid());
    }
    Ok((url, path))
}

fn mount(
    url: &str,
    user: &str,
    password: &str,
    read_only: bool,
    single: bool,
) -> io::Result<Mount> {
    let (mut base, mut prefix) = parse(url)?;
    let file = if single {
        if base.path().ends_with('/') {
            return Err(invalid());
        }
        let local = child_path(Path::new("/"), prefix.file_name().ok_or_else(invalid)?)?;
        prefix.pop();
        base.path_segments_mut()
            .map_err(|_| invalid())?
            .pop()
            .push("");
        Some(local)
    } else {
        if !base.path().ends_with('/') {
            base.path_segments_mut().map_err(|_| invalid())?.push("");
        }
        None
    };
    Ok(Mount {
        endpoint: base.origin().ascii_serialization(),
        base,
        prefix,
        file,
        read_only,
        transport: Transport::new(user, password)?,
    })
}

pub(super) fn open(
    url: &str,
    user: &str,
    password: &str,
    read_only: bool,
    single: bool,
) -> io::Result<Location> {
    let mount = mount(url, user, password, read_only, single)?;
    let path = mount.file.clone().unwrap_or_else(|| "/".into());
    Ok(Location {
        source: Arc::new(mount),
        path,
    })
}

pub fn methods(url: &str, user: &str, password: &str) -> io::Result<Vec<String>> {
    let mount = mount(url, user, password, true, false)?;
    let response = mount
        .transport
        .send("OPTIONS", mount.base.as_str(), &[], body(b""))?;
    valid_status(&response, &[200, 204])?;
    let mut fields = BTreeSet::new();
    for header in response.headers().get_all("allow") {
        for method in header.to_str().map_err(|_| malformed())?.split(',') {
            let method = method.trim();
            if http::Method::from_bytes(method.as_bytes()).is_err() {
                return Err(malformed());
            }
            fields.insert(method.to_string());
        }
    }
    Ok(fields.into_iter().collect())
}

fn valid_status(response: &Response<Incoming>, allowed: &[u16]) -> io::Result<()> {
    if allowed.contains(&response.status().as_u16()) {
        Ok(())
    } else {
        Err(malformed())
    }
}

struct Object {
    entry: Entry,
    etag: Option<String>,
}
impl Object {
    fn strong(&self) -> Option<&str> {
        self.etag.as_deref().filter(|s| {
            s.len() >= 3
                && s.starts_with('"')
                && s.ends_with('"')
                && !s[1..s.len() - 1].contains('"')
                && s.bytes().all(|c| (0x21..=0x7e).contains(&c))
        })
    }
    fn id(&self) -> Option<u128> {
        // Collection ETags can change with every child operation.
        if self.entry.kind != Kind::File {
            return None;
        }
        self.strong().map(|tag| {
            let hash = Sha256::digest(tag.as_bytes());
            let mut first = [0u8; 16];
            first.copy_from_slice(&hash[..16]);
            u128::from_be_bytes(first)
        })
    }
}
fn header<'a>(response: &'a Response<Incoming>, name: &str) -> io::Result<Option<&'a str>> {
    let mut headers = response.headers().get_all(name).iter();
    let first = headers.next();
    if headers.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|h| h.to_str().map_err(|_| malformed()))
        .transpose()
}

impl Mount {
    fn url(&self, path: &Path, folder: bool) -> io::Result<String> {
        if self.file.as_deref().is_some_and(|f| f != path) {
            return Err(invalid());
        }
        let mut components = path.components();
        if components.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        let mut url = self.base.clone();
        if path.parent().is_some() {
            let mut builder = url.path_segments_mut().map_err(|_| invalid())?;
            builder.pop_if_empty();
            for component in components {
                let Component::Normal(name) = component else {
                    return Err(invalid());
                };
                let name = name.to_str().ok_or_else(invalid)?;
                if name.contains('\\') || name.chars().any(char::is_control) {
                    return Err(invalid());
                }
                builder.push(name);
            }
            if folder {
                builder.push("");
            }
        }
        Ok(url.into())
    }

    fn parse_href(&self, href: &str) -> io::Result<PathBuf> {
        let raw = if href.starts_with('/') {
            format!("{}{href}", self.endpoint)
        } else {
            href.to_owned()
        };
        let (url, path) = parse(&raw)?;
        if url.origin() != self.base.origin() {
            return Err(invalid());
        }
        let suffix = path.strip_prefix(&self.prefix).map_err(|_| invalid())?;
        let path = Path::new("/").join(suffix);
        if self.file.as_deref().is_some_and(|f| f != path) {
            return Err(invalid());
        }
        Ok(path)
    }

    fn find(&self, path: &Path, children: bool) -> io::Result<(Object, Vec<Entry>)> {
        if self.file.is_some() {
            return Err(ErrorKind::Unsupported.into());
        }
        let query = |url: &str| {
            self.transport.send(
                "PROPFIND",
                url,
                &[
                    ("Depth", if children { "1" } else { "0" }),
                    ("Content-Type", "application/xml; charset=utf-8"),
                ],
                body(xml::FIND),
            )
        };
        let mut response = query(&self.url(path, children)?)?;
        let redirected = response.status().is_redirection();
        if redirected {
            // Some DAV servers require a trailing slash for collection stats.
            // Only retry our own canonical URL, never a server-chosen target.
            let canonical = self.url(path, true)?;
            let location = header(&response, "location")?.ok_or_else(malformed)?;
            if children
                || path.parent().is_none()
                || (location != canonical
                    && Some(location) != canonical.strip_prefix(&self.endpoint))
            {
                return Err(ErrorKind::PermissionDenied.into());
            }
            response = query(&canonical)?;
        }
        valid_status(&response, &[207])?;
        let items = xml::parse(Reader::new(response))?;
        let mut parent = None;
        let mut entries = Vec::new();
        let mut unique = BTreeSet::new();
        for item in items {
            let target = self.parse_href(&item.href).map_err(|_| malformed())?;
            if !unique.insert(target.clone()) {
                return Err(malformed());
            }
            let kind = if item.folder {
                Kind::Folder
            } else {
                Kind::File
            };
            let mut entry = Entry::posix(target, kind, item.size);
            entry.metadata.modified = item.modified;
            if entry.path == path {
                parent = Some(Object {
                    entry,
                    etag: item.etag,
                });
            } else if children && entry.path.parent() == Some(path) {
                entries.push(entry);
            } else {
                return Err(malformed());
            }
        }
        let parent = parent.ok_or_else(malformed)?;
        if (children || redirected) && parent.entry.kind != Kind::Folder {
            return Err(ErrorKind::NotADirectory.into());
        }
        Ok((parent, entries))
    }

    fn info(&self, path: &Path) -> io::Result<Object> {
        if self.file.is_none() {
            return self.find(path, false).map(|(item, _)| item);
        }
        let response = self
            .transport
            .send("HEAD", &self.url(path, false)?, &[], body(b""))?;
        valid_status(&response, &[200])?;
        let size = header(&response, "content-length")?
            .map(|s| s.parse::<u64>().map_err(|_| malformed()))
            .transpose()?;
        let mut entry = Entry::posix(path.to_owned(), Kind::File, size);
        entry.metadata.modified = header(&response, "last-modified")?
            .map(xml::date)
            .transpose()?;
        Ok(Object {
            entry,
            etag: header(&response, "etag")?.map(str::to_owned),
        })
    }
    fn check(&self, path: &Path, expected: u128) -> io::Result<String> {
        let obj = self.info(path)?;
        if obj.id() != Some(expected) {
            return Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "WebDAV resource changed",
            ));
        }
        obj.etag.ok_or_else(malformed)
    }

    fn get(
        &self,
        path: &Path,
        expected: Option<u128>,
        limit: Option<u64>,
    ) -> io::Result<Box<dyn Read + Send>> {
        if limit == Some(0) {
            return Ok(Box::new(io::empty()));
        }
        let mut headers = vec![];
        let tag = expected.map(|id| self.check(path, id)).transpose()?;
        if let Some(tag) = tag.as_deref() {
            headers.push(("If-Match", tag));
        }
        let range = limit.map(|n| format!("bytes=0-{}", n - 1));
        if let Some(range) = range.as_deref() {
            headers.push(("Range", range));
        }
        let response = self
            .transport
            .send("GET", &self.url(path, false)?, &headers, body(b""))?;
        if let Some(tag) = tag
            && header(&response, "etag")?.is_some_and(|s| s != tag)
        {
            return Err(malformed());
        }
        if header(&response, "content-encoding")?
            .is_some_and(|s| !s.eq_ignore_ascii_case("identity"))
        {
            return Err(malformed());
        }
        if let Some(limit) = limit {
            if response.status() == StatusCode::PARTIAL_CONTENT {
                let (end, total) = header(&response, "content-range")?
                    .and_then(|s| s.strip_prefix("bytes 0-"))
                    .and_then(|s| s.split_once('/'))
                    .ok_or_else(malformed)?;
                let end = end.parse::<u64>().map_err(|_| malformed())?;
                let total = total.parse::<u64>().map_err(|_| malformed())?;
                if end >= limit || end + 1 != limit.min(total) {
                    return Err(malformed());
                }
            } else {
                valid_status(&response, &[200])?;
            }
            return Ok(Box::new(Reader::new(response).take(limit)));
        }
        valid_status(&response, &[200])?;
        Ok(Box::new(Reader::new(response)))
    }

    fn writable(&self, path: &Path) -> io::Result<()> {
        if self.read_only || self.file.is_some() || path.parent().is_none() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    fn relocate(
        &self,
        method: &str,
        source: &Path,
        destination: &Path,
        tag: &str,
    ) -> io::Result<()> {
        self.writable(source)?;
        self.writable(destination)?;
        let dest = self.url(destination, false)?;
        let response = self.transport.send(
            method,
            &self.url(source, false)?,
            &[
                ("If-Match", tag),
                ("Overwrite", "F"),
                ("Destination", &dest),
            ],
            body(b""),
        )?;
        valid_status(&response, &[201])
    }
}

impl FileSource for Mount {
    fn is_remote(&self) -> bool {
        true
    }
    fn publication(&self) -> Publication {
        if self.read_only {
            Publication::ReadOnly
        } else {
            Publication::Conditional
        }
    }
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        Some((&self.endpoint, 0))
    }
    fn storage_path(&self, path: &Path) -> PathBuf {
        self.prefix.join(path.strip_prefix("/").unwrap_or(path))
    }
    fn display_path(&self, path: &Path) -> String {
        self.url(path, false)
            .unwrap_or_else(|_| self.base.to_string())
    }
    fn resolve_uri(&self, uri: &str) -> Option<PathBuf> {
        self.parse_href(uri).ok()
    }
    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.find(folder, true).map(|(_, entries)| entries)
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        match self.info(path) {
            Ok(info) => Ok(Some(info.entry)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
    fn transfer_id(&self, path: &Path) -> io::Result<Option<u128>> {
        if path.parent().is_none() {
            return Ok(None);
        }
        self.info(path).map(|item| item.id())
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.get(path, None, None)
    }
    fn open_checked(&self, path: &Path, id: Option<u128>) -> io::Result<Box<dyn Read + Send>> {
        self.get(path, id, None)
    }
    fn preview(&self, path: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
        self.get(path, None, Some(limit))
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.writable(path)?;
        let response = self.transport.send(
            "MKCOL",
            &self.url(path, true)?,
            &[("If-None-Match", "*")],
            body(b""),
        )?;
        valid_status(&response, &[201])
    }
    fn write_new(&self, path: &Path, input: &mut dyn Read) -> io::Result<()> {
        self.publish(path, None, input)
    }
    fn publish(&self, path: &Path, expected: Option<u128>, input: &mut dyn Read) -> io::Result<()> {
        self.writable(path)?;
        let (size, upload) = stage(input)?;
        let tag = expected.map(|id| self.check(path, id)).transpose()?;
        let condition = match tag.as_deref() {
            Some(tag) => ("If-Match", tag),
            None => ("If-None-Match", "*"),
        };
        let response = self.transport.send(
            "PUT",
            &self.url(path, false)?,
            &[
                condition,
                ("Content-Length", &size.to_string()),
                ("Content-Type", "application/octet-stream"),
            ],
            upload,
        )?;
        if expected.is_some() {
            valid_status(&response, &[200, 204])
        } else {
            valid_status(&response, &[201])
        }
    }
    fn copy_new_checked(&self, from: &Path, to: &Path, expected: Option<u128>) -> io::Result<bool> {
        let Some(expected) = expected else {
            return Ok(false);
        };
        let tag = self.check(from, expected)?;
        match self.relocate("COPY", from, to, &tag) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::Unsupported => Ok(false),
            Err(e) => Err(e),
        }
    }
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        let obj = self.info(from)?;
        let tag = obj.strong().ok_or(ErrorKind::Unsupported)?;
        self.relocate("MOVE", from, to, tag)
    }
    fn remove_checked(&self, path: &Path, kind: Kind, expected: Option<u128>) -> io::Result<()> {
        self.writable(path)?;
        // DAV DELETE on a collection is recursive. An empty listing alone
        // cannot guarantee that no child arrived just before the request.
        if kind != Kind::File {
            return Err(ErrorKind::Unsupported.into());
        }
        let tag = self.check(path, expected.ok_or(ErrorKind::Unsupported)?)?;
        let response = self.transport.send(
            "DELETE",
            &self.url(path, false)?,
            &[("If-Match", &tag)],
            body(b""),
        )?;
        valid_status(&response, &[200, 204])
    }
}
