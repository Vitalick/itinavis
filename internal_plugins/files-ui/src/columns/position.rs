use super::*;

/// A tab's cursor is a name, not a row number. Never restore operation marks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanePosition {
    cursor: Option<String>,
    top: usize,
    left: u32,
    brief_rows: usize,
    computer: bool,
}

impl FilePane {
    pub fn position(&self) -> PanePosition {
        // A save between creating the window and receiving LIST must not erase
        // the cursor saved at the previous shutdown.
        if let Some(position) = &self.restore {
            return position.clone();
        }
        let scroll = self.scroll.0.borrow();
        let top = scroll.last_item_size.map_or(0, |sz| {
            (-scroll.base_handle.offset().y / sz.item.height.max(px(1.))).floor() as usize
        });
        let (handle, brief_rows) = if self.brief() {
            (&self.table.brief_scroll, self.table.brief_rows.get())
        } else {
            (&self.table.detail_scroll, 0)
        };
        PanePosition {
            cursor: self
                .current()
                .and_then(|e| e.path.file_name()?.to_str())
                .map(str::to_owned),
            top,
            left: f32::from(-handle.offset().x).round() as u32,
            brief_rows,
            computer: self.is_computer(),
        }
    }

    /// Archive mounts are transient. Restore the outer file in its real folder.
    pub fn host_position(&self) -> PanePosition {
        if self.folder.source.archive_file().is_none() {
            return self.position();
        }
        PanePosition {
            cursor: self
                .folder
                .host_entry()
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_owned),
            ..Default::default()
        }
    }

    /// Call after setting the tab's listing mode, sort keys and filter. The
    /// first directory read can finish before or after this call.
    pub fn restore_position(&mut self, position: PanePosition, cx: &mut Context<Self>) {
        self.restore = Some(position);
        if self.ready() {
            self.apply_position(cx);
        }
    }

    pub(crate) fn apply_position(&mut self, cx: &mut Context<Self>) {
        let Some(position) = self.restore.take() else {
            return;
        };
        if position.computer {
            self.show_computer(cx);
            return;
        }
        if let Some(name) = position.cursor {
            let Some(i) = self.entries.iter().position(|e| {
                e.path.file_name().and_then(|file| file.to_str()) == Some(name.as_str())
            }) else {
                // A disappeared item should not select a different item by index.
                return;
            };
            self.select(i, cx);
        }
        if self.layout() != FileLayout::List {
            // The number of tiles in a row depends on the new window width.
            self.scroll_to_cursor();
            cx.notify();
            return;
        }
        let left = point(-px(position.left as f32), px(0.));
        if self.brief() && position.brief_rows != 0 {
            self.table.brief_scroll.set_offset(left);
            self.table.restored_rows.set(Some(position.brief_rows));
            self.table.reveal.set(false);
        } else if !self.brief() && position.brief_rows == 0 {
            self.table.detail_scroll.set_offset(left);
            let count = self.entries.len() + usize::from(self.has_parent_row());
            self.scroll.scroll_to_item_strict(
                position.top.min(count.saturating_sub(1)),
                ScrollStrategy::Top,
            );
        }
        cx.notify();
    }
}
