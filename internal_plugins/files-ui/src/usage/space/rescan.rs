use super::*;

impl SpaceAnalysis {
    pub(super) fn toggle_folder(&mut self, id: usize, cx: &mut Context<Self>) {
        if self.pending.is_some()
            || !self.map.as_ref().is_some_and(|map| {
                map.report
                    .nodes
                    .get(id)
                    .is_some_and(|n| n.kind == Kind::Folder)
            })
        {
            return;
        }
        if !self.marked_folders.remove(&id) {
            self.marked_folders.insert(id);
        }
        cx.notify();
    }

    pub(super) fn rescan_selected(&mut self, target: Option<usize>, cx: &mut Context<Self>) {
        let Some(map) = self.map.as_ref() else { return };
        if self.pending.is_some() {
            return;
        }
        let mut ids = self.marked_folders.clone();
        if let Some(id) = target
            && !ids.contains(&id)
        {
            ids = HashSet::from([id]);
        }
        if ids.is_empty() {
            return;
        }
        let Some(owner) = self.pane.upgrade().filter(|p| self.same_source(p.read(cx))) else {
            self.error = Some(label("usage.analysis.source_closed"));
            cx.notify();
            return;
        };
        let pane = owner.read(cx);
        let runs = pane.sizes.runs.clone();
        let location = pane.folder.at(self.path.clone());
        // Do not join an earlier traversal or discard the current snapshot on cancellation.
        runs.invalidate(&self.path, cx);
        let input = ScanInput::Folders(map.report.clone(), map.root, ids);
        self.started = Instant::now();
        self.error = None;
        self.begin(Plan::Start(location, input, runs), cx);
        cx.notify();
    }

    // Node indices and size order change after a rescan. Resolve the current
    // zoom history and row by their original paths, including non-UTF-8 names.
    pub(super) fn restore_position(&self, map: &mut SizeMap) -> usize {
        let Some(old) = &self.map else { return 0 };
        let resolve = |id| {
            let mut at = map.root;
            for name in &old.report.path_below(old.root, id) {
                at = *map.report.nodes[at]
                    .children
                    .iter()
                    .find(|&&child| map.report.nodes[child].name == name)?;
            }
            Some(at)
        };
        map.depth = old.depth;
        for region in &old.zoom {
            let Some(folder) = resolve(region.folder) else {
                break;
            };
            let node = &map.report.nodes[folder];
            if node.kind != Kind::Folder {
                break;
            }
            let start = if region.start < node.children.len() {
                region.start
            } else {
                0
            };
            let bytes = if start == 0 {
                node.bytes
            } else {
                node.children[start..]
                    .iter()
                    .map(|&id| map.report.nodes[id].bytes)
                    .sum()
            };
            map.zoom.push(Region {
                folder,
                start,
                bytes,
            });
        }
        Self::children(old)
            .get(self.row)
            .and_then(|&id| resolve(id))
            .and_then(|id| Self::children(map).iter().position(|&i| i == id))
            .unwrap_or(self.row)
    }
}
