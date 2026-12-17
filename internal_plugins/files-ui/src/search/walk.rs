//! The worker walks each search scope independently. Only the chosen provider
//! sees file names, including when a saved query is reused on a remote pane.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

#[derive(PartialOrd, Ord, PartialEq, Eq)]
struct Group {
    name: Option<String>,
    size: Option<u64>,
    modified: Option<SystemTime>,
    plugin: Option<String>,
}

struct Runner {
    root: Location,
    options: PaneOptions,
    q: Query,
    scan: Scan,
    send: async_channel::Sender<Batch>,
    batch: Batch,
    count: usize,
    tick: Instant,
    candidates: BTreeMap<Group, Vec<PathBuf>>,
    seen: Option<HashSet<PathBuf>>,
    plugin_batch: Vec<Entry>,
    plugin_failed: bool,
    server_batch: Vec<Entry>,
    server_scope: Option<PathBuf>,
}

pub(super) fn walk(
    root: Location,
    options: PaneOptions,
    mut q: Query,
    scan: Scan,
    send: async_channel::Sender<Batch>,
) {
    q.plugins
        .set_unix_paths(root.source.is_remote() && !root.source.virtual_directories());
    let mut runner = Runner {
        root,
        options,
        q,
        scan,
        send,
        batch: Batch::default(),
        count: 0,
        tick: Instant::now(),
        candidates: BTreeMap::new(),
        seen: None,
        plugin_batch: Vec::new(),
        plugin_failed: false,
        server_batch: Vec::new(),
        server_scope: None,
    };
    runner.run();
    if !runner.scan.is_cancelled() {
        let _ = runner.send.send_blocking(runner.batch);
    }
}

impl Runner {
    fn skipped(&mut self, e: io::Error) {
        self.batch.skipped += 1;
        self.batch.problem.get_or_insert_with(|| e.to_string());
    }

    fn keep_going(&mut self) -> bool {
        if self.plugin_failed || self.scan.is_cancelled() || self.send.is_closed() {
            return false;
        }
        if self.count >= MAX_RESULTS {
            self.batch.limited = true;
            return false;
        }
        if self.batch.hits.len() >= 256 || self.tick.elapsed() >= Duration::from_millis(100) {
            if self
                .send
                .send_blocking(std::mem::take(&mut self.batch))
                .is_err()
            {
                return false;
            }
            self.tick = Instant::now();
        }
        true
    }

    fn search_list(&self, name: &str) -> io::Result<Vec<PathBuf>> {
        let path = directory(&self.root, name).ok_or(io::ErrorKind::InvalidInput)?;
        let base = self
            .root
            .at(path.parent().ok_or(io::ErrorKind::InvalidInput)?.to_owned());
        let mut bytes = Vec::new();
        let mut input = self.root.source.open(&path)?;
        let mut block = vec![0; BLOCK];
        while !self.scan.is_cancelled() {
            let n = input.read(&mut block)?;
            if n == 0 {
                break;
            }
            if bytes.len() + n > 4 * 1024 * 1024 {
                return Err(io::Error::other(label("search.error.list_large")));
            }
            bytes.extend_from_slice(&block[..n]);
        }
        let (text, _, errors) = encoding_rs::UTF_8.decode(&bytes);
        let text = if errors {
            encoding_rs::WINDOWS_1251.decode(&bytes).0
        } else {
            text
        };
        let mut paths = Vec::new();
        for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if paths.len() >= MAX_RESULTS {
                return Err(io::Error::other(label("search.error.list_large")));
            }
            paths.push(directory(&base, line).ok_or(io::ErrorKind::InvalidInput)?);
        }
        Ok(paths)
    }

    // Send a status before blocking on the command and before any slow
    // fallback read. These batches never count as hits or skipped files.
    fn publish_step(&mut self, step: Option<SearchStep>) {
        self.batch.step = step;
        let _ = self.send.send_blocking(std::mem::take(&mut self.batch));
        self.tick = Instant::now();
    }

    fn inventory(&mut self, root: &Path, depth: usize) -> Option<itinavis_files::TreeListing> {
        use itinavis_files::ScanFailure;
        if !self.root.source.is_remote() {
            return None;
        }
        let sftp = self.root.source.parallel_tree_reads();
        let selected_root = self.q.rules.selected && depth == 0;
        let levels = if selected_root {
            Some(1)
        } else {
            self.q
                .depth
                .checked_add(1)
                .map(|total| u32::try_from(total.saturating_sub(depth)).unwrap_or(u32::MAX))
        };
        let requires_attrs = self.q.rules.readonly != query::Attr::Any
            || !self.q.plugins.inventory_sufficient(false);
        if !sftp {
            if levels.is_some() || requires_attrs || self.q.rules.selected {
                return None;
            }
            return self
                .root
                .source
                .flat_tree(root, &|| self.check())
                .ok()
                .flatten()
                .filter(|tree| tree.contains_key(root));
        }
        let reason = if self.root.source.is_elevated() {
            SearchReason::Scan(ScanFailure::Elevated)
        } else if selected_root && self.q.text.is_none() {
            // One READDIR suffices for name filters. Text searches instead
            // verify just this level for grep, then scan selected subtrees.
            SearchReason::Selection
        } else if levels == Some(1) && self.q.text.is_none() {
            // One direct listing already supplies everything needed. Running
            // find would still require the same SFTP namespace check.
            SearchReason::CurrentFolder
        } else if !self.q.plugins.inventory_sufficient(true) {
            SearchReason::Metadata
        } else {
            self.publish_step(Some(SearchStep::Find));
            let result = self
                .root
                .source
                .probe_tree(root, levels, &|| self.check(), None)
                .unwrap_or_else(|e| Err(ScanFailure::from_error(&e)));
            if self.check().is_err() {
                return None;
            }
            match result {
                Ok(tree) if !tree.contains_key(root) => SearchReason::Scan(ScanFailure::Incomplete),
                Ok(tree)
                    if requires_attrs
                        && tree.values().flatten().any(|e| {
                            e.kind != Kind::Other
                                && (e.metadata.permissions.is_none()
                                    || e.metadata.uid.is_none()
                                    || e.metadata.gid.is_none())
                        }) =>
                {
                    SearchReason::Metadata
                }
                Ok(tree) => {
                    self.batch.server_tree = true;
                    if self
                        .q
                        .text
                        .as_ref()
                        .is_some_and(|t| t.server_literal.is_none())
                    {
                        let rules = self.q.rules;
                        self.batch.grep_reason = Some(SearchReason::ContentOptions(if rules.hex {
                            "search.progress.hex"
                        } else if rules.text_regex {
                            "search.progress.regex"
                        } else if rules.whole_word {
                            "search.progress.whole_word"
                        } else if !matches!(
                            rules.encoding,
                            query::Encoding::Auto | query::Encoding::Utf8
                        ) {
                            "search.progress.encoding"
                        } else {
                            "search.progress.content_options"
                        }));
                    }
                    self.publish_step(None);
                    return Some(tree);
                }
                Err(reason) => SearchReason::Scan(reason),
            }
        };
        self.batch.find_reason = Some(reason);
        if self.q.text.is_some() {
            self.batch.grep_reason = Some(SearchReason::Unverified);
        }
        self.publish_step(None);
        None
    }

    fn start_scope(&mut self, root: &Path, depth: usize) -> Option<itinavis_files::TreeListing> {
        let tree = self.inventory(root, depth);
        self.batch.server_tree |= tree.is_some();
        self.server_scope = (tree.is_some()
            && self
                .q
                .text
                .as_ref()
                .is_some_and(|t| t.server_literal.is_some()))
        .then(|| root.to_owned());
        tree
    }

    fn run(&mut self) {
        if let Err(e) = self.q.plugins.validate(&self.scan) {
            self.skipped(e);
            return;
        }
        #[cfg(windows)]
        if self.q.index.is_some() {
            if let Err(e) = self.indexed() {
                self.skipped(e);
            }
            return;
        }
        let mut scopes = Vec::new();
        if self.q.roots.is_empty() {
            scopes.push(self.root.path.clone());
        }
        for name in std::mem::take(&mut self.q.roots) {
            if !self.keep_going() {
                return;
            }
            if let Some(list) = name.strip_prefix('@') {
                match self.search_list(list) {
                    Ok(paths) => scopes.extend(paths),
                    Err(e) => self.skipped(e),
                }
            } else if let Some(dir) = directory(&self.root, &name) {
                scopes.push(dir);
            } else {
                self.skipped(io::Error::other(label("search.error.bad_root")));
            }
            if scopes.len() > MAX_RESULTS {
                self.skipped(io::Error::other(label("search.error.list_large")));
                return;
            }
        }
        let mut roots = HashSet::new();
        scopes.retain(|p| roots.insert(p.clone()));
        self.seen = (scopes.len() > 1).then(HashSet::new);
        for scope in scopes {
            if !self.keep_going() {
                return;
            }
            if scope != self.root.path && scope.parent().is_some() {
                match self.root.source.transfer_info(&scope) {
                    Ok(Some(entry)) if entry.kind == Kind::File => {
                        if self.root.source.parallel_tree_reads() {
                            self.batch.find_reason = Some(SearchReason::SingleFile);
                            self.publish_step(None);
                        }
                        self.candidate(entry, scope.parent().unwrap_or(&scope));
                        continue;
                    }
                    Ok(Some(entry)) if entry.kind == Kind::Other => continue,
                    _ => {}
                }
            }
            let mut tree = self.start_scope(&scope, 0);
            let mut pending = vec![(scope.clone(), 0usize)];
            while let Some((dir, depth)) = pending.pop() {
                if !self.keep_going() {
                    return;
                }
                if depth == 1 && self.q.rules.selected && self.root.source.parallel_tree_reads() {
                    self.flush_server();
                    tree = self.start_scope(&dir, depth);
                    if !self.keep_going() {
                        return;
                    }
                }
                let listing = tree
                    .as_mut()
                    .and_then(|t| t.remove(&dir))
                    .map_or_else(|| self.root.source.list_tree(&dir), Ok);
                let items = match listing {
                    Ok(items) => items,
                    Err(e) => {
                        self.skipped(e);
                        continue;
                    }
                };
                for item in items {
                    if !self.keep_going() {
                        return;
                    }
                    if item.kind == Kind::Other || !self.q.visible(&item, self.options) {
                        continue;
                    }
                    if item.path.parent() != Some(&dir) || item.path.file_name().is_none() {
                        self.batch.skipped += 1;
                        continue;
                    }
                    if depth == 0 && self.q.rules.selected && !self.q.selection.contains(&item.path)
                    {
                        continue;
                    }
                    let relative = item.path.strip_prefix(&scope).unwrap_or(&item.path);
                    if item.kind == Kind::Folder {
                        if !self.q.descend(relative) {
                            continue;
                        }
                        if depth < self.q.depth {
                            pending.push((item.path.clone(), depth + 1));
                        }
                    }
                    self.candidate(item, &scope);
                }
            }
            self.flush_server();
            self.server_scope = None;
        }
        self.flush_plugins();
        if self.q.rules.duplicates() && self.keep_going() {
            self.duplicates();
        }
    }

    #[cfg(windows)]
    fn indexed(&mut self) -> io::Result<()> {
        let scope = index::Scope::new(&self.root)?;
        let exe = self.q.index.as_ref().ok_or(io::ErrorKind::InvalidInput)?;
        let output = exe.run(&scope, &self.scan)?;
        let base = self.root.path.clone();
        self.seen = Some(HashSet::new());
        for line in output.trim_start_matches('\u{feff}').lines() {
            if !self.keep_going() {
                return Ok(());
            }
            match scope.candidate(Path::new(line), &self.q, self.options) {
                Ok(Some((entry, _guards))) => {
                    self.candidate(entry, &base);
                    // Finish any native reads before releasing the index path guards.
                    self.flush_plugins();
                }
                Ok(None) => self.batch.visited += 1,
                Err(_) => self.batch.skipped += 1,
            }
        }
        if self.q.rules.duplicates() && self.keep_going() {
            self.duplicates();
        }
        Ok(())
    }

    fn candidate(&mut self, item: Entry, scope: &Path) {
        let relative = item.path.strip_prefix(scope).unwrap_or(&item.path);
        self.batch.visited += 1;
        let archive = item.kind == Kind::File && self.q.open_archive(&item.path);
        let match_entry = self.q.accepts_at(&item, relative);
        if !archive && !match_entry {
            return;
        }
        if let Some(seen) = &mut self.seen
            && !seen.insert(item.path.clone())
        {
            return;
        }
        if archive {
            self.count += archives::search(
                &self.root.at(scope.to_owned()),
                &item,
                &self.q,
                self.options,
                &self.scan,
                &mut self.batch,
                MAX_RESULTS - self.count,
            );
            if self.q.text.is_some() || self.count >= MAX_RESULTS || self.scan.is_cancelled() {
                return;
            }
        }
        if !match_entry {
            return;
        }
        if self.q.plugins.external() {
            self.plugin_batch.push(item);
            if self.plugin_batch.len() >= plugins::BATCH {
                self.flush_plugins();
            }
        } else if self.server_scope.is_some() {
            self.server_batch.push(item);
            if self.server_batch.len() >= 512 {
                self.flush_server();
            }
        } else {
            let group = self.q.plugins.group(&item);
            self.matched(item, group, false);
        }
    }

    fn flush_plugins(&mut self) {
        if self.plugin_batch.is_empty() || !self.keep_going() {
            return;
        }
        let entries = std::mem::take(&mut self.plugin_batch);
        match self.q.plugins.evaluate(&entries, &self.scan) {
            Ok(rows) => {
                for (entry, row) in entries.into_iter().zip(rows) {
                    if !self.keep_going() {
                        return;
                    }
                    if row.accepted {
                        self.matched(entry, row.group, false);
                    }
                }
            }
            Err(e) => {
                // Don't keep restarting a failing compatibility worker.
                self.plugin_failed = true;
                self.skipped(e);
                self.batch.skipped += entries.len() - 1;
            }
        }
    }

    fn check(&self) -> io::Result<()> {
        if self.scan.is_cancelled() || self.send.is_closed() {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    }

    fn flush_server(&mut self) {
        if self.server_batch.is_empty() || !self.keep_going() {
            return;
        }
        let entries = std::mem::take(&mut self.server_batch);
        let sftp = self.root.source.parallel_tree_reads();
        if sftp {
            self.publish_step(Some(SearchStep::Grep));
        }
        let answers = self.server_scope.as_ref().and_then(|root| {
            let text = self.q.text.as_ref()?.server_literal.as_ref()?;
            let paths = entries
                .iter()
                .map(|item| item.path.clone())
                .collect::<Vec<_>>();
            Some(
                self.root
                    .source
                    .probe_text(root, &paths, text, self.q.rules.case, &|| self.check())
                    .unwrap_or_else(|e| Err(itinavis_files::ScanFailure::from_error(&e))),
            )
        });
        if self.check().is_err() {
            return;
        }
        let answers = match answers {
            Some(Ok(matches)) => {
                if sftp && matches.len() != entries.len() {
                    self.batch.grep_reason = Some(SearchReason::UncertainText);
                }
                self.batch.server_text |= !matches.is_empty();
                Some(matches)
            }
            failed => {
                if sftp && let Some(Err(reason)) = failed {
                    self.batch.grep_reason = Some(SearchReason::Scan(reason));
                }
                self.server_scope = None;
                None
            }
        };
        if sftp {
            self.publish_step(None);
        }
        for item in entries {
            if !self.keep_going() {
                return;
            }
            let answer = answers.as_ref().and_then(|a| a.get(&item.path));
            if answer == Some(&self.q.rules.negative) {
                continue;
            }
            // Only a definitive server answer replaces a local content read.
            let group = self.q.plugins.group(&item);
            self.matched(item, group, answer.is_some());
        }
    }

    fn matched(&mut self, item: Entry, plugin: Option<String>, verified: bool) {
        if !verified && let Some(text) = &self.q.text {
            if self.root.source.parallel_tree_reads() {
                self.batch.sftp_reads += 1;
                self.batch
                    .first_read
                    .get_or_insert_with(|| item.path.clone());
            }
            match self
                .root
                .source
                .open(&item.path)
                .and_then(|input| contains(input, text, &self.scan))
            {
                Ok(true) => {}
                Ok(false) => return,
                Err(e) => {
                    self.skipped(e);
                    return;
                }
            }
        }
        let r = self.q.rules;
        if !r.duplicates() {
            self.batch.hits.push(item.path);
            self.count += 1;
            return;
        }
        if (r.dup_size && item.size.is_none())
            || (r.dup_time && item.metadata.modified.is_none())
            || (r.dup_plugin && plugin.is_none())
        {
            self.batch.skipped += 1;
            return;
        }
        let name = r.dup_name.then(|| {
            let value = if r.ignore_extension {
                item.path.file_stem()
            } else {
                item.path.file_name()
            };
            let text = value.unwrap_or_default().to_string_lossy();
            if r.case {
                text.into_owned()
            } else {
                text.to_lowercase()
            }
        });
        let key = Group {
            name,
            plugin: plugin.map(|v| if r.case { v } else { v.to_lowercase() }),
            size: if r.dup_size { item.size } else { None },
            modified: if r.dup_time {
                item.metadata.modified
            } else {
                None
            },
        };
        self.candidates.entry(key).or_default().push(item.path);
    }

    fn duplicates(&mut self) {
        let mut buffer = vec![0; BLOCK];
        for (_, paths) in std::mem::take(&mut self.candidates) {
            if !self.keep_going() {
                return;
            }
            if paths.len() < 2 {
                continue;
            }
            if !self.q.rules.dup_content {
                if !self.publish_group(paths) {
                    return;
                }
                continue;
            }
            let mut by_hash = BTreeMap::<[u8; 32], Vec<PathBuf>>::new();
            for path in paths {
                if !self.keep_going() {
                    return;
                }
                // Duplicate hashes are read later, after the first path guard
                // has been released. Validate and pin the candidate again.
                #[cfg(windows)]
                let _pins = if self.q.index.is_some() {
                    let checked = index::Scope::new(&self.root)
                        .and_then(|scope| scope.candidate(&path, &self.q, self.options));
                    match checked {
                        Ok(Some((item, pins))) if item.kind == Kind::File => Some(pins),
                        _ => {
                            self.batch.skipped += 1;
                            continue;
                        }
                    }
                } else {
                    None
                };
                let digest = self.root.source.open(&path).and_then(|mut reader| {
                    let mut sha = Sha256::new();
                    loop {
                        if self.scan.is_cancelled() {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        let n = reader.read(&mut buffer)?;
                        if n == 0 {
                            return Ok(sha.finalize().into());
                        }
                        sha.update(&buffer[..n]);
                    }
                });
                match digest {
                    Ok(hash) => by_hash.entry(hash).or_default().push(path),
                    Err(e) => self.skipped(e),
                }
            }
            for (_, group) in by_hash {
                if group.len() > 1 && !self.publish_group(group) {
                    return;
                }
            }
        }
    }

    fn publish_group(&mut self, mut group: Vec<PathBuf>) -> bool {
        group.sort_unstable();
        if MAX_RESULTS - self.count < 2 {
            self.batch.limited = true;
            return false;
        }
        for path in group {
            if !self.keep_going() {
                return false;
            }
            self.batch.hits.push(path);
            self.count += 1;
        }
        true
    }
}
