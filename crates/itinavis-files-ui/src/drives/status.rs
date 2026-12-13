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

    fn summary(&self, count: usize, total: usize, exact: bool) -> String {
        let size = if self.known == 0 {
            label("marked_unknown")
        } else {
            let bytes = u64::try_from(self.bytes).map_or_else(
                |_| format!("{} {}", self.bytes, label("unit")),
                |value| format_size(value, exact),
            );
            if self.known == count {
                bytes
            } else {
                format!(
                    "{bytes} · {} {}/{count}",
                    label("marked_partial"),
                    self.known
                )
            }
        };
        format!(
            "{} {count} {} {total} · {size}",
            label("marked"),
            label("marked_of")
        )
    }
}

impl FilePane {
    pub(crate) fn refresh_marked(&mut self) {
        self.marked_size = MarkedSize::default();
        if !self.marked.is_empty() {
            for entry in &self.entries {
                if self.marked.contains(&entry.path) {
                    self.marked_size.add(entry.size);
                }
            }
        }
    }

    pub(crate) fn item_status(&self) -> impl IntoElement + use<> {
        let mut text = if self.marked.is_empty() {
            if self.on_parent() || self.current().is_some() {
                label("cursor_name")
            } else {
                format!("{} · {}", label("items"), self.entries.len())
            }
        } else {
            self.marked_size.summary(
                self.marked.len(),
                self.entries.len(),
                self.options.exact_bytes,
            )
        };
        if self.marked.is_empty() && self.on_parent() {
            text.push_str(" · [..]");
        } else if self.marked.is_empty()
            && let Some(entry) = self.current().filter(|_| !self.nested_map_selection())
        {
            text.push_str(" · ");
            text.push_str(&self.entry_name(&entry.path, entry.kind == Kind::Folder));
            if let Some(bytes) = entry.size {
                text.push_str(" · ");
                text.push_str(&format_size(bytes, self.options.exact_bytes));
            }
        }
        if self.on_folder() && self.active {
            let action = match self.options.folder_space {
                FolderSpace::Measure => "folder_space_measure",
                FolderSpace::MarkAndMeasure | FolderSpace::Mark
                    if self
                        .current()
                        .is_some_and(|e| self.marked.contains(&e.path)) =>
                {
                    "folder_unmark"
                }
                FolderSpace::MarkAndMeasure
                    if !self.folder.source.is_remote() || self.options.auto_measure_remote =>
                {
                    "folder_space_mark_measure"
                }
                _ => "folder_space_mark",
            };
            text.push_str(&format!(
                " · {} · {}",
                label("folder_space_key"),
                label(action)
            ));
        }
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
            })
    }
}
