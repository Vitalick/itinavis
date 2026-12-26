//! Keep a snapshot of the visible search hits above the real file listing.
//! Each click still goes through the pane's ordinary navigation and locks.
use super::*;
use gpui_kit::component::tooltip::Tooltip;

pub(crate) struct Reveal {
    path: PathBuf,
    open_preview: bool,
    origin: Option<WeakEntity<Search>>,
}

struct Hit {
    path: PathBuf,
    archive: Option<PathBuf>,
}

pub(crate) struct SearchPanel {
    root: PathBuf,
    unix_paths: bool,
    hits: Vec<Hit>,
    selected: Option<usize>,
    collapsed: bool,
    scroll: UniformListScrollHandle,
}

impl Search {
    pub(super) fn reveal(&mut self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        self.open_result(i, false, win, cx);
    }

    pub(super) fn preview(&mut self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        if PaneCommand::View.available() {
            self.open_result(i, true, win, cx);
        }
    }

    fn open_result(
        &mut self,
        i: usize,
        open_preview: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(hit) = self.results.hits.get(i) else {
            return;
        };
        let path = self.results.archive_targets.get(hit).unwrap_or(hit).clone();
        let origin = Some(cx.weak_entity());
        self.in_origin(win, cx, move |p, cx| {
            p.go_to_result(
                Reveal {
                    path,
                    open_preview,
                    origin,
                },
                cx,
            )
        });
    }

    pub(super) fn show_results(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.first_result().is_none() {
            return;
        }
        let current = self.cursor.and_then(|i| self.results.hits.get(i));
        let hits: Vec<_> = self
            .visible_hits()
            .map(|hit| Hit {
                archive: self.results.archive_targets.get(hit).cloned(),
                path: hit.clone(),
            })
            .collect();
        let selected = current.and_then(|path| hits.iter().position(|hit| hit.path == *path));
        let panel = SearchPanel {
            root: self.root.path.clone(),
            unix_paths: self.root.unix_paths,
            hits,
            selected,
            collapsed: false,
            scroll: UniformListScrollHandle::default(),
        };
        if let Some(i) = selected {
            panel.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        }
        self.in_origin(win, cx, move |pane, cx| {
            pane.search_panel = Some(panel);
            cx.emit(PaneEvent::Reveal);
            cx.notify();
            Ok(())
        });
    }

    fn in_origin(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut FilePane, &mut Context<FilePane>) -> Result<(), &'static str>,
    ) {
        let result = self
            .pane
            .update(cx, |p, cx| {
                if p.search_offline {
                    return Err("search.results.source_closed");
                }
                if !p.ready() || !self.root.matches(&p.folder) || self.reveal_from != p.folder.path
                {
                    return Err("usage.map.changed");
                }
                apply(p, cx).map(|()| p.activities.clone())
            })
            .unwrap_or(Err("search.results.source_closed"));
        match result {
            Ok(jobs) => jobs.reveal_origin(win, cx),
            Err(key) => {
                self.error = Some(label(key));
                cx.notify();
            }
        }
    }
}

impl FilePane {
    fn go_to_result(&mut self, reveal: Reveal, cx: &mut Context<Self>) -> Result<(), &'static str> {
        let parent = reveal
            .path
            .parent()
            .ok_or("search.results.missing")?
            .to_owned();
        if self.path_locked() && self.folder.path != parent {
            return Err("tabs.status.path_locked");
        }
        cx.emit(PaneEvent::Reveal);
        self.clear_filter(cx);
        self.navigate(parent, Some(reveal.path.clone()), cx);
        if let Some(job) = &mut self.load {
            // A later navigation replaces the entire Load, including this request.
            job.result = Some(reveal);
        } else {
            // The column view may have supplied a cached listing synchronously.
            self.finish_result(reveal, cx);
        }
        Ok(())
    }

    pub(crate) fn finish_result(&mut self, reveal: Reveal, cx: &mut Context<Self>) {
        // A search in a neighbouring split stays visible when it navigates
        // the source. Accept that destination once the listing succeeds.
        // A cancelled or superseded Load never reaches this point.
        if let Some(search) = reveal.origin {
            let folder = self.folder.path.clone();
            cx.defer(move |cx| {
                let _ = search.update(cx, |s, _| s.reveal_from = folder);
            });
        }
        // "Include hidden" may have found an entry excluded by the pane settings.
        // Show just this entry until the next refresh without changing preferences.
        if let Some(i) = self.hidden.iter().position(|e| e.path == reveal.path) {
            self.entries.push(self.hidden.swap_remove(i));
            self.order();
        }
        let Some(i) = self.entries.iter().position(|e| e.path == reveal.path) else {
            self.error = Some(label("search.results.missing"));
            cx.notify();
            return;
        };
        self.select(i, cx);
        if reveal.open_preview
            && self.active
            && self.current().is_some_and(|e| e.path == reveal.path)
        {
            cx.emit(PaneEvent::OpenFile);
        }
    }

    pub(crate) fn search_panel_height(&self, height: Pixels, win: &Window) -> Pixels {
        let Some(panel) = self.search_panel.as_ref().filter(|_| !self.is_computer()) else {
            return px(0.);
        };
        let row = win.rem_size() * 1.75;
        if panel.collapsed {
            row
        } else {
            (row * (panel.hits.len().min(5) + 1) as f32).min((height * 0.35).max(row * 2.))
        }
    }

    pub(crate) fn render_search_panel(&self, height: Pixels, cx: &Context<Self>) -> Option<Div> {
        let panel = self.search_panel.as_ref().filter(|_| height > px(0.))?;
        let header = div()
            .flex()
            .flex_shrink_0()
            .h_7()
            .px_1()
            .gap_1()
            .items_center()
            .bg(cx.theme().muted)
            .child(
                Button::new("search-panel-toggle")
                    .small()
                    .ghost()
                    .aria_expanded(!panel.collapsed)
                    .icon(if panel.collapsed {
                        assets::IconName::ChevronRight
                    } else {
                        assets::IconName::ChevronDown
                    })
                    .label(format!(
                        "{} {}",
                        label("search.results.title"),
                        panel.hits.len()
                    ))
                    .tooltip(label("search.results.panel_toggle"))
                    .on_click(cx.listener(|p, _, _, cx| {
                        if let Some(panel) = &mut p.search_panel {
                            panel.collapsed = !panel.collapsed;
                            cx.notify();
                        }
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_xs()
                    .child(self.folder.source.display_path(&panel.root)),
            )
            .child(
                Button::new("search-panel-close")
                    .small()
                    .ghost()
                    .icon(IconName::Close)
                    .accessibility_label(label("common.dismiss"))
                    .tooltip(label("common.dismiss"))
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.search_panel = None;
                        cx.notify();
                    })),
            );
        Some(
            div()
                .flex()
                .flex_col()
                .h(height)
                .flex_shrink_0()
                .min_w_0()
                .child(header)
                .when(!panel.collapsed, |d| {
                    let hits = uniform_list(
                        "search-panel-list",
                        panel.hits.len(),
                        cx.processor(|p, range: Range<usize>, _, cx| {
                            let Some(panel) = p.search_panel.as_ref() else {
                                return Vec::new();
                            };
                            range
                                .map(|i| {
                                    let hit = &panel.hits[i];
                                    let text =
                                        result_path(&hit.path, &panel.root, panel.unix_paths);
                                    let selected = panel.selected == Some(i);
                                    div()
                                        .id(("search-panel-hit", i))
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label(text.clone())
                                        .h_7()
                                        .flex()
                                        .items_center()
                                        .px_2()
                                        .cursor_pointer()
                                        .when(selected, |d| d.bg(cx.theme().list_active))
                                        .map(|d| {
                                            itinavis_ui_components::motion::hover_fill(
                                                d,
                                                (!selected).then_some(cx.theme().list_hover),
                                            )
                                        })
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_ellipsis_middle()
                                                .child(text.clone()),
                                        )
                                        .tooltip(move |win, cx| {
                                            Tooltip::new(text.clone()).build(win, cx)
                                        })
                                        .on_click(cx.listener(move |p, _, _, cx| {
                                            let Some(panel) = &p.search_panel else { return };
                                            let Some(hit) = panel.hits.get(i) else { return };
                                            let path =
                                                hit.archive.as_ref().unwrap_or(&hit.path).clone();
                                            match p.go_to_result(
                                                Reveal {
                                                    path,
                                                    open_preview: false,
                                                    origin: None,
                                                },
                                                cx,
                                            ) {
                                                Ok(()) => {
                                                    if let Some(panel) = &mut p.search_panel {
                                                        panel.selected = Some(i);
                                                    }
                                                }
                                                Err(key) => p.error = Some(label(key)),
                                            }
                                            cx.notify();
                                        }))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&panel.scroll)
                    .size_full();
                    d.child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(hits)
                            .vertical_scrollbar(&panel.scroll),
                    )
                }),
        )
    }
}
