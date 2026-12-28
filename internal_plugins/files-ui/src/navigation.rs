//! Additional navigation surfaces share the active listing and its file actions.
use super::*;
use gpui_kit::component::scroll::ScrollableElement;

mod tree;
use tree::FolderTree;

/// Folder navigation for a single file pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Navigation {
    /// The active directory listing only.
    #[default]
    Panels,
    /// A folder tree beside the active directory.
    Tree,
    /// The levels visited in this pane and a preview of the selected folder.
    Columns,
}

#[derive(Default)]
pub(super) enum Side {
    #[default]
    Panels,
    Tree(FolderTree),
    Columns(Columns),
}

#[derive(Default)]
pub(super) struct Columns {
    parents: Vec<Column>,
    child: Option<Column>,
    scroll: ScrollHandle,
}

struct Column {
    path: Arc<Path>,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    scroll: UniformListScrollHandle,
    load: Option<(Task<()>, Arc<()>)>,
    error: Option<String>,
}

impl Column {
    fn new(path: Arc<Path>) -> Self {
        Self {
            path,
            entries: Vec::new(),
            visible: Vec::new(),
            scroll: Default::default(),
            load: None,
            error: None,
        }
    }

    fn filter(&mut self, mask: &filter::Mask, options: PaneOptions) {
        self.visible.clear();
        self.visible.extend(
            self.entries.iter().enumerate().filter_map(|(ix, e)| {
                (filter::visible(e, options) && mask.accepts(e)).then_some(ix)
            }),
        );
    }

    fn render(&self, pane: &FilePane, cx: &Context<FilePane>) -> impl IntoElement + Styled + use<> {
        let path = self.path.clone();
        let message = if self.load.is_some() {
            Some(label("status.loading"))
        } else if let Some(error) = &self.error {
            Some(format!("{} · {error}", label("status.failed")))
        } else if self.visible.is_empty() {
            Some(label(if self.entries.is_empty() {
                "files.empty"
            } else {
                "filter.no_match"
            }))
        } else {
            None
        };
        div()
            .id(path.clone())
            .role(Role::ListBox)
            .aria_label(pane.path_label(&path))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(cx.theme().sidebar)
            .child(
                div()
                    .h_8()
                    .px_3()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .bg(cx.theme().list_head)
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .child(pane.entry_name(&path, true)),
                    ),
            )
            .when(
                self.visible.is_empty()
                    && self.load.is_none()
                    && self.error.is_none()
                    && (path.parent().is_some() || pane.options.parent_at_root),
                |d| d.child(pane.parent_row(&path, false, cx)),
            )
            .when_some(message, |d, text| {
                d.child(
                    div()
                        .p_3()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(text),
                )
            })
            .when(!self.visible.is_empty(), |d| {
                d.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list(
                                "level",
                                self.visible.len()
                                    + usize::from(
                                        path.parent().is_some() || pane.options.parent_at_root,
                                    ),
                                cx.processor(move |p, range, _, cx| {
                                    p.column_rows(&path, range, cx)
                                }),
                            )
                            .track_scroll(&self.scroll)
                            .size_full(),
                        )
                        .vertical_scrollbar(&self.scroll),
                )
            })
    }
}

fn name(path: &Path) -> SharedString {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into()
}

impl Side {
    pub(super) fn reset(&mut self) {
        match self {
            Self::Panels => {}
            Self::Tree(tree) => *tree = Default::default(),
            Self::Columns(columns) => *columns = Default::default(),
        }
    }

    fn column(&self, path: &Path) -> Option<&Column> {
        let Self::Columns(columns) = self else {
            return None;
        };
        columns
            .parents
            .iter()
            .chain(&columns.child)
            .find(|c| *c.path == *path)
    }

    pub(super) fn take_child(&mut self, path: &Path) -> Option<Vec<Entry>> {
        if let Self::Tree(tree) = self {
            tree.cancel_listing(path);
        }
        let Self::Columns(columns) = self else {
            return None;
        };
        let child = columns.child.take()?;
        (child.path.as_ref() == path && child.load.is_none() && child.error.is_none())
            .then_some(child.entries)
    }

    pub(super) fn filter_columns(&mut self, mask: &filter::Mask, options: PaneOptions) {
        if let Self::Columns(columns) = self {
            for column in columns.parents.iter_mut().chain(&mut columns.child) {
                column.filter(mask, options);
            }
        }
    }
}

impl FilePane {
    /// Return the current pane's navigation mode.
    pub fn navigation(&self) -> Navigation {
        match self.side {
            Side::Panels => Navigation::Panels,
            Side::Tree(_) => Navigation::Tree,
            Side::Columns(_) => Navigation::Columns,
        }
    }

    /// Switch the surrounding navigation without reloading the active listing.
    pub fn set_navigation(&mut self, mode: Navigation, cx: &mut Context<Self>) {
        if mode == self.navigation() {
            return;
        }
        self.side = match mode {
            Navigation::Panels => Side::Panels,
            Navigation::Tree => Side::Tree(Default::default()),
            Navigation::Columns => Side::Columns(Default::default()),
        };
        self.reconcile_parent_cursor(cx);
        self.reveal_tree(true);
        self.preview_folder(cx);
        self.scroll_to_cursor();
        cx.notify();
    }

    /// Cycle through matching names in display order, keeping the marked set intact.
    pub fn step_letter(&mut self, letter: char, cx: &mut Context<Self>) {
        if !self.ready() || self.nested_map_selection() {
            return;
        }
        let matches = |entry: &Entry| {
            entry
                .path
                .file_name()
                .and_then(|name| name.to_string_lossy().chars().next())
                .is_some_and(|ch| ch.to_lowercase().eq(letter.to_lowercase()))
        };
        let start = match self.selected {
            Some(Row::Entry(ix)) if self.current().is_some_and(matches) => ix + 1,
            _ => 0,
        };
        if let Some(ix) = (start..self.entries.len())
            .chain(0..start)
            .find(|&ix| matches(&self.entries[ix]))
        {
            self.choose(Row::Entry(ix), cx);
        }
    }

    /// Left jumps to the first row or root in panels, and up a level in hierarchical views.
    pub fn navigate_side(&mut self, right: bool, cx: &mut Context<Self>) {
        if self.is_computer() || self.layout() != FileLayout::List {
            self.step(if right { 1 } else { -1 }, cx);
            return;
        }
        if self.brief() {
            self.step_column(right, cx);
            return;
        }
        if self.navigation() == Navigation::Panels {
            if right {
                self.step(isize::MAX, cx);
            } else if self.options.left_to_root {
                self.root(cx);
            } else {
                self.step(isize::MIN, cx);
            }
            return;
        }
        if !right {
            self.parent(cx);
        } else if self.current().is_some_and(|e| e.kind == Kind::Folder) {
            self.open(cx);
        }
    }

    pub(super) fn prepare_columns(&mut self, target: &Path) {
        let Side::Columns(columns) = &mut self.side else {
            return;
        };
        columns.child = None;
        if self.branch.is_none()
            && target.parent() == Some(&self.folder.path)
            && !self.history.is_empty()
        {
            // Move the existing listing into its level instead of issuing another LIST.
            let mut parent = Column::new(Arc::from(self.folder.path.as_path()));
            parent.entries = std::mem::take(&mut self.entries);
            parent.visible.extend(0..parent.entries.len());
            parent.entries.append(&mut self.hidden);
            parent.scroll = std::mem::take(&mut self.scroll);
            columns.parents.push(parent);
        } else if target != self.folder.path {
            if let Some(ix) = columns.parents.iter().position(|c| *c.path == *target) {
                self.scroll = columns.parents[ix].scroll.clone();
                columns.parents.truncate(ix);
            } else {
                columns.parents.clear();
            }
        }
    }

    pub(super) fn preview_folder(&mut self, cx: &mut Context<Self>) {
        if self.pending_visit().is_some() {
            return;
        }
        let Side::Columns(columns) = &mut self.side else {
            return;
        };
        let selected = match self.selected {
            Some(Row::Entry(ix)) => self.entries.get(ix).filter(|e| e.kind == Kind::Folder),
            _ => None,
        };
        columns
            .scroll
            .scroll_to_item(columns.parents.len() + usize::from(selected.is_some()));
        let Some(entry) = selected else {
            columns.child = None;
            return;
        };
        if columns
            .child
            .as_ref()
            .is_some_and(|c| *c.path == entry.path)
        {
            return;
        }
        let path = Arc::<Path>::from(entry.path.as_path());
        let mut column = Column::new(path.clone());
        let source = self.folder.source.clone();
        let lifetime = Arc::new(());
        let check = listing_probe(&lifetime);
        let task = cx.spawn(async move |owner, cx| {
            let folder = path.clone();
            let result = cx
                .background_spawn(async move { source.list_checked(&folder, &check) })
                .await;
            let _ = owner.update(cx, |pane, cx| {
                let Side::Columns(columns) = &mut pane.side else {
                    return;
                };
                let Some(column) = columns.child.as_mut().filter(|c| c.path == path) else {
                    return;
                };
                column.load = None;
                match result {
                    Ok(entries) => {
                        column.entries = entries;
                        column.filter(&pane.mask, pane.options);
                    }
                    Err(error) => column.error = Some(error.to_string()),
                }
                cx.notify();
            });
        });
        column.load = Some((task, lifetime));
        columns.child = Some(column);
    }

    fn column_rows(
        &self,
        folder: &Arc<Path>,
        range: Range<usize>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(column) = self.side.column(folder) else {
            return Vec::new();
        };
        range
            .filter_map(|ix| {
                let Some(ix) = ix.checked_sub(usize::from(
                    folder.parent().is_some() || self.options.parent_at_root,
                )) else {
                    return Some(self.parent_row(folder, false, cx));
                };
                let entry = column.entries.get(*column.visible.get(ix)?)?;
                let path = Arc::<Path>::from(entry.path.as_path());
                let folder = folder.clone();
                let directory = entry.kind == Kind::Folder;
                let item = self.entry_name(&path, directory);
                let style = self.options.selection;
                let selected = self.folder.path.starts_with(path.as_ref());
                let hover = cx.theme().list_hover;
                let full_path = self.path_label(&path);
                Some(
                    style
                        .row(div(), selected, false, self.active, cx)
                        .id(path.clone())
                        .test_support()
                        .role(Role::ListBoxOption)
                        .aria_label(item.clone())
                        .aria_selected(selected)
                        .tooltip(move |win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(full_path.clone())
                                .build(win, cx)
                        })
                        .h_8()
                        .when(self.options.compact, |d| d.h_6())
                        .w_full()
                        .flex()
                        .items_center()
                        .px_2()
                        .gap_2()
                        .map(|d| {
                            itinavis_ui_components::motion::hover_fill(
                                d,
                                (!selected).then_some(hover),
                            )
                        })
                        .child(self.entry_icon(entry, false, 1., cx))
                        .child(style.name(item, selected, false, entry.hidden, cx))
                        .when(directory, |d| {
                            d.child(Icon::new(assets::IconName::ChevronRight).small())
                        })
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            let Some(column) = pane.side.column(&folder) else {
                                return;
                            };
                            if column
                                .visible
                                .get(ix)
                                .is_none_or(|&i| column.entries[i].path != *path)
                            {
                                return;
                            }
                            cx.emit(PaneEvent::Activate);
                            pane.navigate(folder.to_path_buf(), Some(path.to_path_buf()), cx);
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }

    pub(super) fn navigation_view(&self, cx: &Context<Self>) -> AnyElement {
        let listing = self.listing(cx);
        let body = div().flex().items_stretch().flex_1().min_w_0().min_h_0();
        match &self.side {
            Side::Panels => listing.into_any_element(),
            Side::Columns(_) if self.pending_visit().is_some() => listing.into_any_element(),
            Side::Tree(tree) => body
                .child(tree.render(cx))
                .child(listing)
                .into_any_element(),
            Side::Columns(columns) => {
                let border = cx.theme().border;
                let parents: Vec<_> = columns.parents.iter().map(|c| c.render(self, cx)).collect();
                let child = columns.child.as_ref().map(|c| c.render(self, cx));
                let scroll = columns.scroll.clone();
                body.relative()
                    .child(container_query(move |size, window, _| {
                        // Keep two full side columns around a 19rem listing when each
                        // has at least 10rem. Narrow panes scroll one level at a time.
                        let rem = window.rem_size();
                        let width = size.width;
                        let (side, count) = if width >= rem * 39. {
                            ((width - rem * 19.) / 2., 2.)
                        } else {
                            (width * 0.38, 1.)
                        };
                        let side = side.min(rem * 14.).floor();
                        if scroll.bounds().size.width != width {
                            scroll.scroll_to_item(parents.len() + usize::from(child.is_some()));
                        }
                        div()
                            .id("levels")
                            .test_support()
                            .size_full()
                            .flex()
                            .items_stretch()
                            .overflow_x_scroll()
                            .track_scroll(&scroll)
                            .children(
                                parents
                                    .into_iter()
                                    .map(|c| c.w(side).border_r_1().border_color(border)),
                            )
                            .child(listing.min_w(width - side * count))
                            .when_some(child, |d, c| {
                                d.child(c.w(side).border_l_1().border_color(border))
                            })
                    }))
                    .horizontal_scrollbar(&columns.scroll)
                    .into_any_element()
            }
        }
    }
}
