use super::{Mount, key};
use itinavis_files::versions::{History, Revision, VersionStore};
use itinavis_s3::Object;
use std::io::{self, ErrorKind, Read};
use std::path::Path;

impl Mount {
    fn revision(&self, path: &Path, selected: &Revision) -> io::Result<Object> {
        Ok(Object {
            key: key(&self.prefix, path, false)?,
            size: selected.size.ok_or(ErrorKind::NotFound)?,
            modified: selected.modified,
            etag: selected.etag.clone(),
            version_id: Some(selected.id.clone()),
            storage_class: selected.storage_class.clone(),
        })
    }
}

impl VersionStore for Mount {
    fn history(&self, path: &Path, cursor: Option<&str>) -> io::Result<History> {
        let page = self
            .client
            .versions(&key(&self.prefix, path, false)?, cursor)?;
        let entries = page
            .entries
            .into_iter()
            .map(|version| Revision {
                id: version.object.version_id.unwrap_or_default(),
                etag: version.object.etag,
                current: version.latest,
                size: (!version.deleted).then_some(version.object.size),
                modified: version.object.modified,
                storage_class: version.object.storage_class,
            })
            .collect();
        Ok(History {
            entries,
            next: page.next,
        })
    }

    fn read_revision(
        &self,
        path: &Path,
        selected: &Revision,
        limit: Option<u64>,
    ) -> io::Result<Box<dyn Read + Send>> {
        self.client
            .open_version(&self.revision(path, selected)?, limit)
    }

    fn properties(&self, path: &Path, selected: &Revision) -> io::Result<Vec<(String, String)>> {
        self.client
            .version_properties(&self.revision(path, selected)?)
    }

    fn tags(&self, path: &Path, selected: &Revision) -> io::Result<Vec<(String, String)>> {
        self.client.version_tags(&self.revision(path, selected)?)
    }

    fn restore(&self, path: &Path, selected: &Revision, current: &Revision) -> io::Result<()> {
        self.writable()?;
        if selected.current || !current.current {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.client.restore_version(
            &self.revision(path, selected)?,
            &self.revision(path, current)?,
        )?;
        Ok(())
    }
}
