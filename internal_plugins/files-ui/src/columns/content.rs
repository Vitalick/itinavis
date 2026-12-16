//! Metadata columns are opt-in. Neither startup nor opening the column
//! editor itself should run third-party library code.
use super::*;
use hashlink::LinkedHashMap;
use itinavis_plugins::{Addon, registry};
use serde_json::json;
use std::{io, time::SystemTime};

pub(crate) const BATCH: usize = 16;
const CACHE_ROWS: usize = 512;
pub(crate) const MAX_COLUMNS: usize = 32;

pub(crate) fn providers() -> impl Iterator<Item = &'static Addon> {
    registry().addons().iter().filter(|addon| {
        addon.kind == "content" && addon.adapter.as_deref() == Some("wdx") && addon.can_launch()
    })
}

pub(super) fn split(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("wdx.")?.split_once('.')
}

impl ColumnSet {
    pub(super) fn can_show(&self, id: &str) -> bool {
        let Some((plugin, _)) = split(id) else {
            return true;
        };
        self.fields
            .iter()
            .filter(|f| f.visible && split(&f.id).is_some_and(|(p, _)| p == plugin))
            .count()
            < MAX_COLUMNS
    }

    pub(super) fn toggle_provider_field(&mut self, id: &str) {
        if split(id).is_none() {
            return;
        }
        let can_show = self.can_show(id);
        if let Some(column) = self.fields.iter_mut().find(|f| f.id == id) {
            column.visible = !column.visible && can_show;
        } else if can_show {
            self.fields.push(Column {
                id: id.into(),
                width: 155,
                visible: true,
            });
        }
    }
}

fn prefix(addon: &Addon) -> String {
    let provider = addon.id.strip_prefix("wdx-").unwrap_or(&addon.id);
    format!("wdx.{provider}.")
}

pub(super) fn discover(addon: &Addon) -> io::Result<Vec<String>> {
    let prefix = prefix(addon);
    Ok(field_names(addon)?
        .into_iter()
        .map(|name| format!("{prefix}{name}"))
        .collect())
}

pub(crate) fn field_names(addon: &Addon) -> io::Result<Vec<String>> {
    let bytes = addon.invoke(json!({"op":"content","mode":"fields"}), 1024 * 1024)?;
    let names = serde_json::from_slice::<Vec<String>>(&bytes)?;
    Ok(names
        .into_iter()
        .filter(|name| !name.is_empty() && !name.contains(char::is_control))
        .take(1024)
        .collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Revision(Option<u64>, Option<SystemTime>);

impl From<&Entry> for Revision {
    fn from(entry: &Entry) -> Self {
        Self(entry.size, entry.metadata.modified)
    }
}

struct Row {
    revision: Revision,
    // Cache empty field results too. A missing key means "not requested".
    values: BTreeMap<String, Option<String>>,
}

#[derive(Default)]
pub(super) struct Cache {
    rows: LinkedHashMap<PathBuf, Row>,
    busy: bool,
    failed: HashSet<String>,
}

struct Query<'a> {
    addon: &'a Addon,
    columns: Vec<String>,
    files: Vec<(PathBuf, Revision)>,
}

impl Query<'_> {
    fn run(&self) -> io::Result<Vec<Vec<Option<String>>>> {
        let fields: Vec<_> = self
            .columns
            .iter()
            .filter_map(|s| split(s).map(|(_, f)| f))
            .collect();
        let paths: Vec<_> = self.files.iter().map(|(p, _)| p).collect();
        read_fields(self.addon, &fields, &paths)
    }
}

pub(crate) fn read_fields(
    addon: &Addon,
    fields: &[&str],
    paths: &[&PathBuf],
) -> io::Result<Vec<Vec<Option<String>>>> {
    let request = json!({"op":"content","mode":"values","fields":fields,"paths":paths});
    let bytes = addon.invoke(request, 1024 * 1024)?;
    let rows: Vec<Vec<Option<String>>> = serde_json::from_slice(&bytes)?;
    if rows.len() != paths.len() || rows.iter().any(|r| r.len() != fields.len()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(rows)
}

impl Cache {
    fn get(&self, file: &Entry) -> Option<&Row> {
        self.rows
            .get(&file.path)
            .filter(|r| r.revision == Revision::from(file))
    }

    fn next<'a>(
        &self,
        set: &ColumnSet,
        entries: &[Entry],
        enabled: impl IntoIterator<Item = &'a Addon>,
    ) -> Option<Query<'a>> {
        for addon in enabled {
            if self.failed.contains(&addon.id) {
                continue;
            }
            let prefix = prefix(addon);
            let columns: Vec<_> = set
                .fields
                .iter()
                .filter(|c| c.visible && c.id.starts_with(&prefix))
                .take(MAX_COLUMNS)
                .map(|c| c.id.clone())
                .collect();
            if columns.is_empty() {
                continue;
            }
            let files: Vec<_> = entries
                .iter()
                .filter(|e| {
                    e.kind == Kind::File
                        && e.path.is_absolute()
                        && e.path.to_str().is_some()
                        && addon.matches_path(&e.path)
                })
                .filter(|e| {
                    self.get(e)
                        .is_none_or(|row| columns.iter().any(|id| !row.values.contains_key(id)))
                })
                .take(BATCH)
                .map(|e| (e.path.clone(), Revision::from(e)))
                .collect();
            if !files.is_empty() {
                return Some(Query {
                    addon,
                    columns,
                    files,
                });
            }
        }
        None
    }

    fn store(
        &mut self,
        path: PathBuf,
        revision: Revision,
        columns: &[String],
        values: Vec<Option<String>>,
    ) {
        let mut row = self
            .rows
            .remove(&path)
            .filter(|old| old.revision == revision)
            .unwrap_or_else(|| Row {
                revision,
                values: BTreeMap::new(),
            });
        row.values.extend(columns.iter().cloned().zip(values));
        self.rows.insert(path, row);
        if self.rows.len() > CACHE_ROWS {
            self.rows.pop_front();
        }
    }
}

impl FilePane {
    pub(super) fn column_value(&self, entry: &Entry, id: &str) -> Option<String> {
        if split(id).is_none() {
            return values::value(entry, id, self.options.exact_bytes);
        }
        if self.folder.source.is_remote() || !self.folder.source.local_staging() {
            return None;
        }
        self.table.content.get(entry)?.values.get(id)?.clone()
    }

    pub(super) fn load_content_columns(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if self.table.content.busy
            || !self
                .columns
                .local
                .fields
                .iter()
                .any(|c| c.visible && split(&c.id).is_some())
            || self.folder.source.is_remote()
            || !self.folder.source.local_staging()
            || self.navigation() == Navigation::Columns
            || !self.ready()
        {
            return;
        }
        let parent = usize::from(self.has_parent_row());
        let start = range.start.saturating_sub(parent);
        let end = range.end.saturating_sub(parent).min(start + CACHE_ROWS);
        let Some(entries) = self.entries.get(start..end) else {
            return;
        };
        let Some(query) = self.table.content.next(self.set(), entries, providers()) else {
            return;
        };
        self.table.content.busy = true;
        let job = cx.background_spawn(async move {
            let result = query.run();
            (query, result)
        });
        cx.spawn(async move |owner, cx| {
            let (query, result) = job.await;
            let _ = owner.update(cx, |pane, cx| {
                let cache = &mut pane.table.content;
                cache.busy = false;
                match result {
                    Ok(rows) => {
                        for ((path, revision), values) in query.files.into_iter().zip(rows) {
                            cache.store(path, revision, &query.columns, values);
                        }
                    }
                    Err(_) => {
                        // Do not repeatedly restart a crashing or timed-out worker.
                        cache.failed.insert(query.addon.id.clone());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Addon, BATCH, Cache, ColumnSet, Entry, Kind, MAX_COLUMNS, SystemTime, json};

    #[test]
    fn columns_are_opt_in_and_cannot_sort_by_partial_data() {
        let mut set = ColumnSet::default();
        let id = "wdx.hash.Count.bytes";
        set.toggle_provider_field(id);
        set.normalize();
        let column = set.fields.last().unwrap();
        assert!(column.visible);
        assert_eq!(column.id, id);
        assert_eq!(column.title(), "Count · bytes · hash");
        set.change_sort(id, false);
        assert_eq!(set.sort[0].id, "name");
        set.toggle_provider_field(id);
        assert!(!set.fields.last().unwrap().visible);
        for i in 0..MAX_COLUMNS {
            set.toggle_provider_field(&format!("wdx.hash.{i}"));
        }
        assert!(!set.can_show(id));
        assert!(set.can_show("wdx.other.Count"));
    }

    #[test]
    fn only_uncached_matching_files_are_queried_and_batches_are_bounded() {
        let addon: Addon = serde_json::from_value(json!({
            "api":1, "id":"wdx-demo", "kind":"content", "adapter":"wdx",
            "program":"demo.wdx", "extensions":["txt"]
        }))
        .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let mut entries: Vec<_> = (0..BATCH + 3)
            .map(|n| Entry::posix(temp.path().join(format!("{n}.txt")), Kind::File, Some(4)))
            .collect();
        entries[0].kind = Kind::Folder;
        entries[1].path.set_extension("exe");
        let mut cache = Cache::default();
        let mut set = ColumnSet::default();
        assert!(cache.next(&set, &entries, [&addon]).is_none());
        set.toggle_provider_field("wdx.demo.Type");
        let query = cache.next(&set, &entries, [&addon]).unwrap();
        assert_eq!(query.files.len(), BATCH);
        assert_eq!(query.files[0].0, entries[2].path);
        for (path, revision) in query.files {
            cache.store(path, revision, &query.columns, vec![None]);
        }
        assert!(cache.next(&set, &entries[..BATCH + 2], [&addon]).is_none());
        entries[2].size = Some(5);
        entries[3].metadata.modified = Some(SystemTime::UNIX_EPOCH);
        let query = cache.next(&set, &entries, [&addon]).unwrap();
        assert_eq!(query.files.len(), 3);
        cache.failed.insert(addon.id.clone());
        assert!(cache.next(&set, &entries, [&addon]).is_none());
    }
}
