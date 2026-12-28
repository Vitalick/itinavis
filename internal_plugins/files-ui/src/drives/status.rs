use super::*;

/// Updated when marks or file sizes change, never by scanning rows in render().
#[derive(Default)]
pub(crate) struct MarkedSize {
    pub known: usize,
    pub bytes: u128,
}

impl MarkedSize {
    pub fn add(&mut self, size: Option<u64>) {
        if let Some(size) = size {
            self.known += 1;
            self.bytes += u128::from(size);
        }
    }

    pub fn remove(&mut self, size: Option<u64>) {
        if let Some(size) = size {
            self.known -= 1;
            self.bytes -= u128::from(size);
        }
    }

    fn summary(&self, count: usize, exact: bool, counts: bool) -> String {
        if self.known == 0 {
            label("selection.unknown")
        } else {
            let bytes = u64::try_from(self.bytes).map_or_else(
                |_| format!("{} {}", self.bytes, label("units.byte")),
                |value| format_size(value, exact),
            );
            if self.known == count {
                bytes
            } else if !counts {
                format!("{} · {bytes}", label("selection.partial"))
            } else {
                format!(
                    "{bytes} · {} {}/{count}",
                    label("selection.partial"),
                    self.known
                )
            }
        }
    }
}

impl FilePane {
    pub(crate) fn refresh_marked(&mut self) {
        self.marked_size = MarkedSize::default();
        if self.current_folder_marked() {
            self.marked_size.add(self.current_folder_entry().size);
        } else if !self.marked.is_empty() {
            for entry in &self.entries {
                if self.marked.contains(&entry.path) {
                    self.marked_size.add(entry.size);
                }
            }
        }
    }

    pub(super) fn status_text(&self) -> String {
        let fields = self.options.status_fields;
        let marked = self.marked.len();
        let total = self.entries.len();
        let entry = self.current().filter(|_| !self.nested_map_selection());
        let mut parts = Vec::new();
        if marked > 0 && (fields.counts || fields.size) {
            let mut summary = label("selection.marked");
            if self.current_folder_marked() {
                summary.push_str(&format!(" · {}", self.path_label(&self.folder.path)));
            } else if fields.counts {
                summary.push_str(&format!(" {marked} {} {total}", label("selection.of")));
            }
            parts.push(summary);
            if fields.size {
                parts.push(self.marked_size.summary(
                    marked,
                    self.options.exact_bytes,
                    fields.counts,
                ));
            }
        }
        // Never attach cursor metadata to the size or count of the marked set.
        let cursor = parts.len();
        if marked == 0 && fields.name && self.on_parent() {
            parts.push("[..]".into());
        }
        if let Some(entry) = entry {
            if marked == 0 && fields.name {
                parts.push(
                    self.entry_name(&entry.path, entry.kind == Kind::Folder)
                        .to_string(),
                );
            }
            if marked == 0
                && fields.size
                && let Some(bytes) = entry.size
            {
                parts.push(format_size(bytes, self.options.exact_bytes));
            }
            if fields.metadata {
                parts.extend(columns::status_metadata(entry));
            }
        }
        if parts.len() > cursor {
            parts.insert(cursor, label("settings.style.cursor_name"));
        }
        if (fields.total && (marked == 0 || !fields.counts))
            || (marked == 0 && fields.counts && parts.is_empty())
        {
            parts.push(format!("{} · {total}", label("status.items")));
        }
        if fields.hints
            && self.active
            && (self.on_folder() || (self.on_parent() && self.can_mark_cursor()))
        {
            let action = match self.options.folder_space {
                FolderSpace::Measure => "usage.folder.space_measure",
                FolderSpace::MarkAndMeasure | FolderSpace::Mark
                    if self
                        .cursor_path()
                        .is_some_and(|path| self.marked.contains(path)) =>
                {
                    "usage.folder.unmark"
                }
                FolderSpace::MarkAndMeasure
                    if !self.folder.source.is_remote() || self.options.auto_measure_remote =>
                {
                    "usage.folder.space_mark_measure"
                }
                _ => "usage.folder.space_mark",
            };
            parts.push(label("usage.folder.space_key"));
            parts.push(label(action));
        }
        parts.join(" · ")
    }

    pub(crate) fn item_status(&self) -> Option<impl IntoElement + use<>> {
        let text = self.status_text();
        if text.is_empty() {
            return None;
        }
        Some(
            div()
                .id("item-status")
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .min_w_0()
                .flex_1()
                .truncate()
                .child(text.clone())
                .tooltip(move |win, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(win, cx)
                }),
        )
    }
}
