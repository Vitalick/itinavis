use super::*;
use gpui_kit::component::Icon;
use std::collections::{HashMap, HashSet};

pub(super) struct Entries {
    pub sections: Vec<Section>,
}

pub(super) struct Section {
    pub name: String,
    pub rows: Vec<Row>,
}

pub(super) struct Row {
    pub(super) id: Option<usize>,
    pub(super) path: PathBuf,
    pub(super) title: String,
}

impl Entries {
    pub fn new(list: &BookmarkList, cx: &App) -> Self {
        let mut entries = Self::favorites(&list.paths);
        if let Some(owner) = list.pane.upgrade()
            && matches!(list.scope, Scope::Saved(Owner::Local))
        {
            let pane = owner.read(cx);
            let mut seen: HashSet<_> = list
                .paths
                .iter()
                .map(|b| crate::settings::bookmark_key(&b.path))
                .collect();
            let mut add = |name, rows: Vec<Row>| {
                let rows = rows
                    .into_iter()
                    .filter(|row| {
                        seen.insert(crate::settings::bookmark_key(&row.path.to_string_lossy()))
                    })
                    .collect::<Vec<_>>();
                if !rows.is_empty() {
                    entries.sections.push(Section {
                        name: label(name),
                        rows,
                    });
                }
            };
            add(
                "places.explorer",
                pane.pinned_places(cx)
                    .iter()
                    .map(|path| Row {
                        id: None,
                        title: path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        path: path.clone(),
                    })
                    .collect(),
            );
            add(
                "bookmarks.system",
                pane.system_places(cx)
                    .iter()
                    .map(|(name, path)| Row {
                        id: None,
                        title: label(name),
                        path: path.clone(),
                    })
                    .collect(),
            );
        }
        entries
    }

    fn favorites(items: &[Bookmark]) -> Self {
        let mut sections = Vec::new();
        let mut groups = HashMap::new();
        for (index, item) in items.iter().enumerate() {
            let section = *groups.entry(&item.group).or_insert_with(|| {
                sections.push(Section {
                    name: if item.group.is_empty() {
                        label("places.favorites")
                    } else {
                        item.group.clone()
                    },
                    rows: Vec::new(),
                });
                sections.len() - 1
            });
            sections[section].rows.push(Row {
                id: Some(index),
                path: PathBuf::from(&item.path),
                title: item.name.clone(),
            });
        }
        Self { sections }
    }

    fn row(&self, ix: IndexPath) -> Option<&Row> {
        self.sections.get(ix.section)?.rows.get(ix.row)
    }

    pub fn path(&self, ix: IndexPath) -> Option<PathBuf> {
        Some(self.row(ix)?.path.clone())
    }

    pub fn favorite(&self, ix: IndexPath) -> Option<usize> {
        self.row(ix)?.id
    }

    pub fn position(&self, id: usize) -> Option<IndexPath> {
        self.sections
            .iter()
            .enumerate()
            .find_map(|(section, group)| {
                group
                    .rows
                    .iter()
                    .position(|row| row.id == Some(id))
                    .map(|row| IndexPath::new(row).section(section))
            })
    }

    pub fn neighbor(&self, id: usize, up: bool) -> Option<usize> {
        let mut ix = self.position(id)?;
        ix.row = ix.row.checked_add_signed(if up { -1 } else { 1 })?;
        self.favorite(ix)
    }
}

struct DragBookmark {
    dialog: EntityId,
    from: usize,
}

struct DragLabel(String);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .py_1()
            .px_3()
            .text_sm()
            .max_w(rems(24.))
            .truncate()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .border_1()
            .border_color(cx.theme().link)
            .child(self.0.clone())
    }
}

impl Row {
    pub fn item(&self, list: &BookmarkList, cx: &Context<BookmarkList>) -> CommandItem {
        let path = self.path.to_string_lossy().into_owned();
        let title = self.title.clone();
        let text = if title.is_empty() {
            path.clone()
        } else {
            format!("{title} · {path}")
        };
        let item = CommandItem::new()
            .label(text.clone())
            .checked(Some(&path) == list.current.as_ref());
        let location = self.path.clone();
        let local = matches!(list.scope, Scope::Saved(Owner::Local));
        let folder_icon = move || {
            if local {
                itinavis_files_ui::FileIcon::local_folder(&location)
            } else {
                itinavis_files_ui::FileIcon::by_type(&location, true)
            }
        };
        let Some(id) = self.id else {
            return item.child(move |_, _| {
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(folder_icon())
                    .child(div().min_w_0().flex_1().truncate().child(text.clone()))
            });
        };
        let owner = cx.weak_entity();
        let group = &list.paths[id].group;
        item.keywords([group.clone()]).child(move |_, cx| {
            let owner = owner.clone();
            let preview = text.clone();
            div()
                .id(("bookmark-drag", id))
                .test_support()
                .min_w_0()
                .flex_1()
                .flex()
                .gap_2()
                .items_center()
                .child(
                    Icon::new(assets::IconName::GripVertical)
                        .small()
                        .text_color(cx.theme().muted_foreground),
                )
                .child(folder_icon())
                .when(!title.is_empty(), |d| {
                    d.child(div().max_w(relative(0.45)).truncate().child(title.clone()))
                })
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .text_ellipsis_middle()
                        .whitespace_nowrap()
                        .when(!title.is_empty(), |d| {
                            d.text_color(cx.theme().muted_foreground)
                        })
                        .child(path.clone()),
                )
                .on_drag(
                    DragBookmark {
                        dialog: owner.entity_id(),
                        from: id,
                    },
                    move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| DragLabel(preview.clone()))
                    },
                )
                .drag_over::<DragBookmark>(|d, _, _, cx| {
                    d.border_t_2().border_color(cx.theme().link)
                })
                .on_drop(move |drag: &DragBookmark, _, cx| {
                    if drag.dialog == owner.entity_id() {
                        cx.stop_propagation();
                        let _ = owner.update(cx, |list, cx| list.reorder(drag.from, id, cx));
                    }
                })
        })
    }
}

impl BookmarkList {
    pub(super) fn reorder(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if !self.busy && from != to && from < self.paths.len() && to < self.paths.len() {
            let mut paths = self.paths.clone();
            let group = paths[to].group.clone();
            let mut item = paths.remove(from);
            item.group = group;
            paths.insert(to, item);
            self.moved_to = Some(to);
            self.change(paths, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bookmark, Entries, IndexPath};

    #[test]
    fn filtered_group_rows_map_back_to_the_original_favorite() {
        let mut items = ["/a", "/b", "/c"].map(|p| Bookmark::new(p.into()));
        items[0].group = "Work".into();
        items[2].group = "Work".into();
        let entries = Entries::favorites(&items);
        assert_eq!(entries.sections.len(), 2);
        assert_eq!(entries.neighbor(2, true), Some(0));
        assert_eq!(entries.neighbor(1, false), None);
        assert_eq!(entries.favorite(IndexPath::new(0).section(1)), Some(1));
        assert_eq!(
            entries.path(entries.position(2).unwrap()).unwrap().to_str(),
            Some("/c")
        );
    }
}
