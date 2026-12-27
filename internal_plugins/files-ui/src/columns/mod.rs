//! Listing format is independent of navigation. Finder columns still represent folders.
use super::*;
use serde::{Deserialize, Serialize};
use std::{cell::Cell, collections::BTreeMap};

mod brief;
pub(super) mod content;
mod cursor;
mod editor;
mod header;
mod icons;
mod tiles;
pub use editor::edit_column_settings;
mod position;
mod render;
pub use position::PanePosition;
#[cfg(test)]
mod tests;
mod values;
pub(super) use values::value as listing_value;

pub(super) fn status_metadata(entry: &Entry) -> impl Iterator<Item = String> + '_ {
    ["modified", "attributes", "permissions"]
        .into_iter()
        .filter_map(move |field| values::value(entry, field, false))
}

/// Stable string IDs leave room for provider fields (for example "wdx.plugin.field").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub id: String,
    pub width: u16,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortKey {
    pub id: String,
    pub descending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnSet {
    pub fields: Vec<Column>,
    pub brief: bool,
    pub layout: FileLayout,
    pub brief_width: u16,
    pub pin_name: bool,
    pub sort: Vec<SortKey>,
}

/// File presentation, independent of the window chrome and of the file source.
/// The legacy `brief` flag only applies to the list layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileLayout {
    #[default]
    List,
    SmallIcons,
    LargeIcons,
    Gallery,
}

impl FileLayout {
    pub(crate) fn available(self) -> bool {
        self != Self::Gallery
            || itinavis_plugins::menu_action(itinavis_plugins::Plugin::Viewer, "Gallery")
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileColors {
    pub foreground: Option<u32>,
    pub background: Option<u32>,
    pub marked: Option<u32>,
    pub cursor: Option<u32>,
    pub cursor_text: Option<u32>,
    pub inverse_cursor: bool,
    pub inverse_selection: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnSettings {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub drives: BTreeMap<String, DriveStyle>,
    pub local: ColumnSet,
    pub remote: ColumnSet,
    pub named: BTreeMap<String, ColumnSet>,
    pub font_family: Option<String>,
    pub font_size: Option<u16>,
    pub font_weight: Option<u16>,
    pub light: FileColors,
    pub dark: FileColors,
}

impl Default for ColumnSettings {
    fn default() -> Self {
        Self {
            drives: BTreeMap::new(),
            local: ColumnSet::default(),
            remote: ColumnSet::new(true),
            named: BTreeMap::new(),
            font_family: None,
            font_size: None,
            font_weight: None,
            light: FileColors::default(),
            dark: FileColors::default(),
        }
    }
}

impl Default for ColumnSet {
    fn default() -> Self {
        Self::new(false)
    }
}

/// Translate built-in column IDs without changing saved layouts or provider fields.
pub fn column_title(id: &str) -> String {
    if let Some((provider, field)) = content::split(id) {
        return format!("{} · {provider}", field.replace('.', " · "));
    }
    label(match id {
        "name" => "columns.name",
        "size" => "columns.size",
        "extension" => "columns.extension",
        "modified" => "columns.modified",
        "attributes" => "columns.attributes",
        "permissions" => "columns.permissions",
        "owner" => "columns.owner",
        "group" => "columns.group",
        _ => return id.to_owned(),
    })
}

impl Column {
    pub(crate) fn title(&self) -> String {
        column_title(&self.id)
    }

    fn minimum(&self) -> u16 {
        if self.id == "name" { 84 } else { 42 }
    }

    // A user-specified width, including an imported or provider field,
    // stays in pixels. Give filenames twice their usual share of spare space.
    fn weight(&self) -> f32 {
        if self.visible && DEFAULT_WIDTHS.contains(&(self.id.as_str(), self.width)) {
            f32::from(self.width) * if self.id == "name" { 2. } else { 1. }
        } else {
            0.
        }
    }
}

const DEFAULT_WIDTHS: [(&str, u16); 8] = [
    ("name", 174),
    ("extension", 65),
    ("size", 90),
    ("modified", 134),
    ("attributes", 78),
    ("permissions", 76),
    ("owner", 84),
    ("group", 84),
];

impl ColumnSet {
    fn new(remote: bool) -> Self {
        let fields = DEFAULT_WIDTHS
            .into_iter()
            .map(|(id, width)| Column {
                id: id.into(),
                width,
                visible: match id {
                    "attributes" => crate::appearance::listing::has_attributes(remote),
                    "permissions" => !crate::appearance::listing::has_attributes(remote),
                    "owner" | "group" => remote,
                    _ => true,
                },
            })
            .collect();
        Self {
            fields,
            brief: false,
            layout: FileLayout::List,
            brief_width: 175,
            pin_name: true,
            sort: vec![SortKey {
                id: "name".into(),
                descending: false,
            }],
        }
    }

    pub fn set_width(&mut self, id: &str, width: u16) {
        if let Some(column) = self.fields.iter_mut().find(|f| f.id == id) {
            column.width = width.clamp(column.minimum(), 1600);
        }
    }

    fn normalize(&mut self) {
        let mut ids = HashSet::new();
        self.fields
            .retain(|f| !f.id.is_empty() && ids.insert(f.id.clone()));
        for mut field in Self::default().fields {
            if ids.insert(field.id.clone()) {
                field.visible = false;
                self.fields.push(field);
            }
        }
        for field in &mut self.fields {
            field.visible |= field.id == "name";
            field.width = field.width.clamp(field.minimum(), 1600);
        }
        if self.pin_name
            && let Some(ix) = self.fields.iter().position(|f| f.id == "name")
        {
            self.fields[..=ix].rotate_right(1);
        }
        self.brief_width = self.brief_width.clamp(80, 1200);
        self.sort
            .retain(|key| content::split(&key.id).is_none() && ids.remove(&key.id));
        if self.sort.is_empty() {
            self.sort = Self::default().sort;
        }
    }

    fn change_sort(&mut self, id: &str, append: bool) {
        // Metadata is queried only for visible rows. It cannot order a directory.
        if content::split(id).is_some() {
            return;
        }
        let initial = matches!(id, "size" | "modified");
        if append {
            if let Some(ix) = self.sort.iter().position(|s| s.id == id) {
                if self.sort[ix].descending != initial && self.sort.len() > 1 {
                    self.sort.remove(ix);
                } else {
                    self.sort[ix].descending = !self.sort[ix].descending;
                }
            } else {
                self.sort.push(SortKey {
                    id: id.into(),
                    descending: initial,
                });
            }
        } else {
            let descending = self
                .sort
                .first()
                .filter(|s| s.id == id)
                .map_or(initial, |s| !s.descending);
            self.sort = vec![SortKey {
                id: id.into(),
                descending,
            }];
        }
    }

    fn move_field(&mut self, ix: usize, target: usize) {
        if ix < self.fields.len()
            && target < self.fields.len()
            && (!self.pin_name || (ix != 0 && target != 0))
        {
            let field = self.fields.remove(ix);
            self.fields.insert(target, field);
        }
    }
}

#[derive(Default)]
pub(super) struct Table {
    pub(super) selection_bounds: crate::selection::SelectionBounds,
    content: content::Cache,
    tiles: tiles::Tiles,
    cursor: cursor::Cursor,
    detail_scroll: ScrollHandle,
    brief_scroll: ScrollHandle,
    brief_rows: Cell<usize>,
    brief_layout: std::cell::RefCell<brief::Layout>,
    brief_page: Cell<usize>,
    restored_rows: Cell<Option<usize>>,
    pub(super) reveal: Cell<bool>,
    widths: std::cell::RefCell<Vec<Pixels>>,
    offset: Cell<Pixels>,
    resize: Option<(usize, Pixels, Pixels)>,
}

impl FilePane {
    pub(super) fn reset_cursor_motion(&mut self) {
        self.table.cursor = Default::default();
    }

    pub fn columns(&self) -> &ColumnSettings {
        &self.columns
    }

    pub(crate) fn set(&self) -> &ColumnSet {
        if self.folder.host_entry().source.is_remote() {
            &self.columns.remote
        } else {
            &self.columns.local
        }
    }

    fn set_mut(&mut self) -> &mut ColumnSet {
        if self.folder.host_entry().source.is_remote() {
            &mut self.columns.remote
        } else {
            &mut self.columns.local
        }
    }

    pub fn set_columns(&mut self, mut settings: ColumnSettings, cx: &mut Context<Self>) {
        settings.local.normalize();
        settings.remote.normalize();
        if self.columns == settings {
            return;
        }
        let old = self.set().sort.clone();
        self.columns = settings;
        self.reconcile_parent_cursor(cx);
        self.table.brief_layout.get_mut().clear();
        if old != self.set().sort {
            self.reorder(cx);
        }
        self.table.detail_scroll.set_offset(Point::default());
        self.scroll_to_cursor();
        cx.notify();
    }

    pub(crate) fn commit_columns(&mut self, cx: &mut Context<Self>) {
        self.scroll_to_cursor();
        cx.emit(PaneEvent::ColumnsChanged);
        cx.notify();
    }

    pub fn brief(&self) -> bool {
        self.set().brief
            && self.layout() == FileLayout::List
            && self.navigation() != Navigation::Columns
    }

    pub fn set_brief(&mut self, brief: bool, cx: &mut Context<Self>) {
        self.change_layout(FileLayout::List, brief, cx);
    }

    pub fn layout(&self) -> FileLayout {
        // Keep a saved gallery preference intact for when the viewer returns.
        // All rendering, cursor movement and preview creation use this value.
        if self.navigation() == Navigation::Columns || !self.set().layout.available() {
            FileLayout::List
        } else {
            self.set().layout
        }
    }

    pub fn set_layout(&mut self, layout: FileLayout, cx: &mut Context<Self>) {
        if layout.available() {
            self.change_layout(layout, false, cx);
        }
    }

    fn change_layout(&mut self, layout: FileLayout, brief: bool, cx: &mut Context<Self>) {
        if self.navigation() == Navigation::Columns {
            self.set_navigation(Navigation::Panels, cx);
        }
        self.set_mut().layout = layout;
        self.set_mut().brief = brief;
        self.reconcile_parent_cursor(cx);
        self.reset_cursor_motion();
        self.commit_columns(cx);
    }

    pub fn toggle_brief(&mut self, cx: &mut Context<Self>) {
        self.set_brief(!self.brief(), cx);
    }

    pub fn sort(&mut self, by_size: bool, cx: &mut Context<Self>) {
        self.sort_column(if by_size { "size" } else { "name" }, false, cx)
    }

    pub(crate) fn sort_column(&mut self, id: &str, append: bool, cx: &mut Context<Self>) {
        self.interrupt_navigation(cx);
        self.set_mut().change_sort(id, append);
        self.reorder(cx);
        self.commit_columns(cx);
    }

    pub(crate) fn size_sort(&self) -> bool {
        self.set().sort.iter().any(|key| key.id == "size")
    }

    pub(crate) fn order(&mut self) {
        self.table.brief_layout.get_mut().clear();
        self.gestures = Default::default();
        let set = if self.folder.host_entry().source.is_remote() {
            &self.columns.remote
        } else {
            &self.columns.local
        };
        values::sort(&mut self.entries, &set.sort);
    }

    pub(crate) fn reorder(&mut self, cx: &mut Context<Self>) {
        let path = self.current().map(|e| e.path.clone());
        self.order();
        if let Some(path) = path
            && let Some(ix) = self.entries.iter().position(|e| e.path == path)
        {
            self.set_cursor(Row::Entry(ix), cx);
        }
    }
}
