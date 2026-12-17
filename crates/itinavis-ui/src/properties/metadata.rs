use itinavis_files::{Entry, EntryMetadata, Kind, Location, Publication};
use std::path::Component;

const CHANGED: &str = "properties.changed";
const FAILED: &str = "properties.failed";
const UNVERIFIED: &str = "properties.unverified";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Access {
    Mode(u32),
    Readonly(bool),
}

pub(super) fn parse_mode(text: &str) -> Option<Access> {
    let text = text.trim();
    let digits = if text.len() == 4 {
        text.strip_prefix('0')?
    } else {
        text
    };
    if digits.len() != 3 || !digits.bytes().all(|b| matches!(b, b'0'..=b'7')) {
        return None;
    }
    u32::from_str_radix(digits, 8).ok().map(Access::Mode)
}

#[derive(Clone)]
pub(super) struct Snapshot {
    pub entry: Entry,
    pub link: bool,
    pub access: Option<Access>,
    identity: Option<u128>,
}

impl Snapshot {
    pub(super) fn read(folder: &Location, selected: &Entry) -> Result<Self, &'static str> {
        let path = &selected.path;
        if path.parent() != Some(&folder.path)
            || !path.has_root()
            || path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err(CHANGED);
        }
        let source = &folder.source;
        let entry = source
            .transfer_info(path)
            .map_err(|_| FAILED)?
            .ok_or(CHANGED)?;
        if entry.path != *path {
            return Err(CHANGED);
        }
        let mut access = None;
        let mut identity = None;
        let link = entry.kind == Kind::Other && source.is_link(path).unwrap_or(false);
        if entry.kind == selected.kind
            && entry.kind != Kind::Other
            && source.publication() == Publication::Staged
            && !source.virtual_directories()
        {
            // The drivers apply 0777 only. Never erase sticky/set-id bits implicitly.
            let supported = match (entry.metadata.permissions, entry.metadata.attributes) {
                (Some(mode @ 0..=0o777), _) => Some(Access::Mode(mode)),
                (None, Some(flags)) if source.local_staging() && entry.kind == Kind::File => {
                    Some(Access::Readonly(flags & 1 != 0))
                }
                _ => None,
            };
            if supported.is_some()
                && let Ok(id) = source.transfer_id(path)
                && (!source.local_staging() || id.is_some())
            {
                access = supported;
                identity = id;
            }
        }
        Ok(Self {
            entry,
            link,
            access,
            identity,
        })
    }

    pub(super) fn apply(&self, folder: &Location, requested: Access) -> Result<(), &'static str> {
        let mut patch = EntryMetadata::default();
        match (self.access, requested) {
            (Some(Access::Mode(_)), Access::Mode(bits @ 0..=0o777)) => {
                patch.permissions = Some(bits)
            }
            (Some(Access::Readonly(_)), Access::Readonly(value)) => {
                let flags = self.entry.metadata.attributes.ok_or(CHANGED)?;
                patch.attributes = Some(flags & !1 | u32::from(value));
            }
            _ => return Err(CHANGED),
        }
        let source = &folder.source;
        // Never follow a replaced parent or target when applying a path-based change.
        for parent in folder.path.ancestors() {
            if source.is_link(parent).map_err(|_| CHANGED)? {
                return Err(CHANGED);
            }
        }
        let path = &self.entry.path;
        let now = Self::read(folder, &self.entry)?;
        if now.identity != self.identity
            || now.access != self.access
            || now.entry.kind != self.entry.kind
            || now.entry.size != self.entry.size
            || now.entry.metadata != self.entry.metadata
            || source.is_link(path).map_err(|_| CHANGED)?
        {
            return Err(CHANGED);
        }
        source
            .set_file_info(path, &patch, false, true)
            .map_err(|_| UNVERIFIED)?;
        let after = Self::read(folder, &self.entry).map_err(|_| UNVERIFIED)?;
        if after.identity != self.identity || after.access != Some(requested) {
            return Err(UNVERIFIED);
        }
        Ok(())
    }
}
