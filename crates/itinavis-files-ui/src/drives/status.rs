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

    fn summary(&self, count: usize, exact: bool) -> String {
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
        format!("{} {count} · {size}", label("marked"))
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
            format!("{} · {}", label("items"), self.entries.len())
        } else {
            self.marked_size
                .summary(self.marked.len(), self.options.exact_bytes)
        };
        if self.on_parent() {
            text.push_str(" · [..]");
        } else if let Some(entry) = self.current().filter(|_| !self.nested_map_selection()) {
            text.push_str(" · ");
            text.push_str(&self.entry_name(&entry.path, entry.kind == Kind::Folder));
            if let Some(bytes) = entry.size {
                text.push_str(" · ");
                text.push_str(&format_size(bytes, self.options.exact_bytes));
            }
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
