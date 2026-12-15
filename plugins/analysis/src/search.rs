//! An index over a single immutable subtree. Queries perform no filesystem or network I/O.
use crate::{Kind, Report, Scan};
use std::{io, path::Path, sync::Arc, time::SystemTime};

pub struct Index {
    report: Arc<Report>,
    root: usize,
    by_size: Vec<usize>,
}

#[derive(Default)]
pub struct Query {
    pub name: String,
    pub path: String,
    pub extension: String,
    pub min_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
    pub modified_since: Option<SystemTime>,
    pub modified_before: Option<SystemTime>,
    pub kind: Option<Kind>,
}

impl Index {
    pub fn build(report: Arc<Report>, root: usize, scan: &Scan) -> io::Result<Self> {
        scan.check()?;
        let mut pending = report
            .nodes
            .get(root)
            .ok_or(io::ErrorKind::InvalidInput)?
            .children
            .clone();
        let mut by_size = Vec::new();
        while let Some(id) = pending.pop() {
            scan.check()?;
            let node = report.nodes.get(id).ok_or(io::ErrorKind::InvalidData)?;
            if by_size.len() >= report.nodes.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if node.kind != Kind::Other {
                by_size.push(id);
                pending.extend(&node.children);
            }
        }
        by_size.sort_unstable_by_key(|&id| (std::cmp::Reverse(report.nodes[id].bytes), id));
        scan.check()?;
        Ok(Self {
            report,
            root,
            by_size,
        })
    }

    /// The caller can page the resulting ids without duplicating long paths.
    pub fn search(&self, query: &Query, scan: &Scan) -> io::Result<Vec<usize>> {
        scan.check()?;
        let name = query.name.to_lowercase();
        let path = query.path.replace('\\', "/").to_lowercase();
        let extension = query.extension.trim_start_matches('.').to_lowercase();
        let nodes = &self.report.nodes;
        let mut ids = Vec::new();
        let start = self
            .by_size
            .partition_point(|&id| query.max_bytes.is_some_and(|max| nodes[id].bytes > max));
        for &id in &self.by_size[start..] {
            scan.check()?;
            let node = &nodes[id];
            if query.min_bytes.is_some_and(|min| node.bytes < min) {
                break;
            }
            if query.kind.is_some_and(|k| k != node.kind)
                || query
                    .modified_since
                    .is_some_and(|t| node.modified.is_none_or(|m| m < t))
                || query
                    .modified_before
                    .is_some_and(|t| node.modified.is_none_or(|m| m >= t))
                || (!name.is_empty() && !node.name.to_string_lossy().to_lowercase().contains(&name))
                || (!extension.is_empty()
                    && Path::new(&node.name)
                        .extension()
                        .is_none_or(|e| e.to_string_lossy().to_lowercase() != extension))
                || (!path.is_empty()
                    && !self
                        .report
                        .path_below(self.root, id)
                        .to_string_lossy()
                        .replace('\\', "/")
                        .to_lowercase()
                        .contains(&path))
            {
                continue;
            }
            ids.push(id);
        }
        Ok(ids)
    }
}

#[test]
fn filters_reuse_the_snapshot_and_preserve_scope_after_disk_changes() {
    use crate::{Analyzer, FolderSize, Location};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("sub");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("Тест.TXT"), b"text").unwrap();
    std::fs::write(dir.join("empty"), b"").unwrap();
    std::fs::write(temp.path().join("test.txt"), b"text").unwrap();
    let scan = Scan::default();
    let report = Arc::new(
        FolderSize
            .breakdown(
                &Location {
                    source: Arc::new(itinavis_files::LocalFiles),
                    path: temp.path().into(),
                },
                &scan,
            )
            .unwrap(),
    );
    let root = report.nodes.iter().position(|n| n.name == "sub").unwrap();
    let index = Index::build(report.clone(), root, &scan).unwrap();
    drop(temp);
    let all = index.search(&Query::default(), &scan).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(report.nodes[all[1]].bytes, 0);
    let q = Query {
        name: "тес".into(),
        path: "тест".into(),
        extension: ".txt".into(),
        min_bytes: Some(4),
        max_bytes: Some(4),
        modified_since: Some(SystemTime::UNIX_EPOCH),
        ..Default::default()
    };
    assert_eq!(index.search(&q, &scan).unwrap(), all[..1]);
    assert!(
        index
            .search(
                &Query {
                    modified_before: Some(SystemTime::UNIX_EPOCH),
                    ..q
                },
                &scan
            )
            .unwrap()
            .is_empty()
    );
    scan.cancel();
    assert!(index.search(&Query::default(), &scan).is_err());
}
