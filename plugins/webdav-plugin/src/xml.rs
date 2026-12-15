use super::wire::malformed;
use quick_xml::{
    NsReader,
    events::Event,
    name::{Namespace, ResolveResult},
};
use serde::Deserialize;
use std::{
    io::{self, Read},
    time::SystemTime,
};

pub(super) const FIND:&[u8]=br#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:"><D:prop><D:resourcetype/><D:getetag/><D:getcontentlength/><D:getlastmodified/></D:prop></D:propfind>"#;

#[derive(Deserialize)]
struct Multi {
    #[serde(default)]
    response: Vec<Response>,
}
#[derive(Deserialize)]
struct Response {
    href: String,
    status: Option<String>,
    #[serde(default)]
    propstat: Vec<PropStat>,
}
#[derive(Deserialize)]
struct PropStat {
    status: String,
    prop: Properties,
}
#[derive(Deserialize, Default)]
struct Properties {
    resourcetype: Option<ResourceType>,
    getetag: Option<String>,
    getcontentlength: Option<String>,
    getlastmodified: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceType {
    collection: Option<Collection>,
}
#[derive(Deserialize)]
struct Collection {}

pub(super) struct Item {
    pub href: String,
    pub folder: bool,
    pub etag: Option<String>,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
}

pub(super) fn date(text: &str) -> io::Result<SystemTime> {
    chrono::DateTime::parse_from_rfc2822(text)
        .map(Into::into)
        .map_err(|_| malformed())
}

fn status(text: &str) -> io::Result<u16> {
    let mut parts = text.split_ascii_whitespace();
    if !parts.next().is_some_and(|s| s.starts_with("HTTP/")) {
        return Err(malformed());
    }
    parts
        .next()
        .ok_or_else(malformed)?
        .parse()
        .map_err(|_| malformed())
}

fn merge<T>(target: &mut Option<T>, input: Option<T>) -> io::Result<()> {
    if let Some(value) = input
        && target.replace(value).is_some()
    {
        return Err(malformed());
    }
    Ok(())
}

impl Response {
    fn item(self) -> io::Result<Item> {
        if self.status.is_some() || self.href.is_empty() {
            return Err(malformed());
        }
        let mut props = Properties::default();
        for group in self.propstat {
            let item = group.prop;
            match status(&group.status)? {
                200 => {}
                404 if item.resourcetype.is_none() => continue,
                401 | 403 => return Err(io::ErrorKind::PermissionDenied.into()),
                _ => return Err(malformed()),
            }
            merge(&mut props.resourcetype, item.resourcetype)?;
            merge(&mut props.getetag, item.getetag)?;
            merge(&mut props.getcontentlength, item.getcontentlength)?;
            merge(&mut props.getlastmodified, item.getlastmodified)?;
        }
        let folder = props
            .resourcetype
            .ok_or_else(malformed)?
            .collection
            .is_some();
        let size = if folder {
            None
        } else {
            props
                .getcontentlength
                .map(|s| s.parse::<u64>().map_err(|_| malformed()))
                .transpose()?
        };
        let modified = props.getlastmodified.as_deref().map(date).transpose()?;
        Ok(Item {
            href: self.href,
            folder,
            etag: props.getetag,
            size,
            modified,
        })
    }
}

pub(super) fn parse(input: impl Read) -> io::Result<Vec<Item>> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(malformed());
    }
    // Serde strips XML namespace prefixes. Validate the DAV envelope before
    // using it to infer absence, especially when planning a mirror operation.
    let mut reader = NsReader::from_reader(bytes.as_slice());
    let mut depth = 0usize;
    let mut root = false;
    loop {
        let (ns, event) = reader.read_resolved_event().map_err(|_| malformed())?;
        let start = matches!(event, Event::Start(_));
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                if !matches!(ns, ResolveResult::Bound(Namespace(b"DAV:"))) || depth >= 64 {
                    return Err(malformed());
                }
                if depth == 0 {
                    if root || tag.local_name().as_ref() != b"multistatus" {
                        return Err(malformed());
                    }
                    root = true;
                }
                if depth == 1 && tag.local_name().as_ref() != b"response" {
                    return Err(malformed());
                }
                depth += usize::from(start);
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or_else(malformed)?,
            Event::DocType(_) => return Err(malformed()),
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 || !root {
        return Err(malformed());
    }
    let list: Multi = quick_xml::de::from_reader(bytes.as_slice()).map_err(|_| malformed())?;
    list.response.into_iter().map(Response::item).collect()
}
