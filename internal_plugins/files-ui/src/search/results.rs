//! The search owns the original hits, including archive members. Sort and
//! filter a list of indices so preview, navigation and copying agree on paths.
use super::masks::Masks;
use super::*;
use gpui_kit::component::{input::InputEvent, menu::PopupMenu, tooltip::Tooltip};

const CLIPBOARD_NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Name,
    Path,
}

pub(super) struct SearchResultsView {
    filter: Entity<InputState>,
    mode: FilterMode,
    error: Option<&'static str>,
    sort: Option<(Sort, bool)>,
    rows: Vec<usize>,
    _events: Subscription,
}

fn rows(
    hits: &[PathBuf],
    needle: &str,
    mode: FilterMode,
    sort: Option<(Sort, bool)>,
) -> Result<Vec<usize>, &'static str> {
    let masks = Masks::for_results(needle, mode)?;
    let mut rows: Vec<_> = (0..hits.len())
        .filter(|&i| {
            let path = &hits[i];
            if needle.is_empty() {
                return true;
            }
            if mode.regex
                && !std::path::is_separator('\\')
                && path.as_os_str().as_encoded_bytes().contains(&b'\\')
            {
                return masks.matches(Path::new(&path.to_string_lossy().replace('\\', "/")));
            }
            masks.matches(path)
        })
        .collect();
    if let Some((sort, descending)) = sort {
        rows.sort_by_cached_key(|&i| {
            let path = &hits[i];
            let name = (sort == Sort::Name).then(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
            });
            (name, path.to_string_lossy().to_lowercase())
        });
        if descending {
            rows.reverse();
        }
    }
    Ok(rows)
}

impl Search {
    fn result_count(&self) -> usize {
        self.result_view
            .as_ref()
            .map_or(self.results.hits.len(), |v| v.rows.len())
    }

    fn result_index(&self, row: usize) -> usize {
        self.result_view.as_ref().map_or(row, |v| v.rows[row])
    }

    pub(super) fn first_result(&self) -> Option<usize> {
        (self.result_count() != 0).then(|| self.result_index(0))
    }

    pub(super) fn visible_hits(&self) -> impl Iterator<Item = &PathBuf> {
        (0..self.result_count()).map(|row| &self.results.hits[self.result_index(row)])
    }

    pub(super) fn filter_focused(&self, win: &Window, cx: &App) -> bool {
        self.result_view
            .as_ref()
            .is_some_and(|v| v.filter.focus_handle(cx).is_focused(win))
    }

    fn focused_row(&self) -> Option<usize> {
        let i = self.cursor?;
        match &self.result_view {
            Some(view) => view.rows.iter().position(|&id| id == i),
            None => Some(i),
        }
    }

    pub(super) fn step(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(last) = self.result_count().checked_sub(1) else {
            return;
        };
        let row = if up {
            self.focused_row().map_or(last, |i| i.saturating_sub(1))
        } else {
            self.focused_row().map_or(0, |i| (i + 1).min(last))
        };
        self.cursor = Some(self.result_index(row));
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
        cx.stop_propagation();
    }

    fn result_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers != Modifiers::default() {
            return;
        }
        let Some(i) = self.cursor.or_else(|| self.first_result()) else {
            return;
        };
        match event.keystroke.key.as_str() {
            "enter" => self.reveal(i, win, cx),
            "up" | "down" => {
                self.cursor = Some(i);
                self.step(event.keystroke.key == "up", cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn update_results(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = &mut self.result_view {
            let result = rows(
                &self.results.hits,
                &v.filter.read(cx).value(),
                v.mode,
                v.sort,
            );
            v.error = result.as_ref().err().copied();
            v.rows = result.unwrap_or_default();
        }
        let row = self.focused_row();
        if self.cursor.is_some() && row.is_none() {
            self.cursor = self.first_result();
        }
        if self.result_count() > 0 {
            self.scroll
                .scroll_to_item(row.unwrap_or(0), ScrollStrategy::Top);
        }
        cx.notify();
    }

    fn remove_result(&mut self, i: usize, cx: &mut Context<Self>) {
        let row = self.focused_row().unwrap_or(0);
        let hit = self.results.hits.remove(i);
        if !self.results.hits.contains(&hit) {
            self.results.archive_targets.remove(&hit);
        }
        self.cursor = None;
        self.update_results(cx);
        if let Some(last) = self.result_count().checked_sub(1) {
            let row = row.min(last);
            self.cursor = Some(self.result_index(row));
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    fn full_path(&self, path: &Path) -> String {
        if let Some(archive) = self.results.archive_targets.get(path)
            && let Ok(member) = path.strip_prefix(archive)
        {
            // Only the archive belongs to the provider. Formatting the member
            // as a provider path can lose it on encoded storage backends.
            let mut text = self.root.display_path(archive);
            if self.root.remote {
                text.push('/');
                text.push_str(&member.to_string_lossy().replace('\\', "/"));
            } else {
                text.push(std::path::MAIN_SEPARATOR);
                text.push_str(&member.to_string_lossy());
            }
            text
        } else {
            self.root.display_path(path)
        }
    }

    fn result_actions(
        &mut self,
        i: usize,
        path: &Path,
        menu: PopupMenu,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        if self.results.hits.get(i).is_none_or(|hit| hit != path) {
            return menu;
        }
        self.cursor = Some(i);
        cx.notify();
        let item = |key, shortcut, f: fn(&mut Self, usize, &mut Window, &mut Context<Self>)| {
            let owner = cx.weak_entity();
            let path = path.to_owned();
            crate::shortcut::file_menu_item(key, shortcut).on_click(move |_, win, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.results.hits.get(i) == Some(&path) {
                        f(s, i, win, cx);
                    }
                });
            })
        };
        menu.item(item("search.results.reveal", "Enter", |s, i, win, cx| {
            s.reveal(i, win, cx)
        }))
        .when(PaneCommand::View.available(), |menu| {
            menu.item(item("common.preview", "F3", |s, i, win, cx| {
                s.preview(i, win, cx)
            }))
        })
        .item(item("search.results.show_panel", "", |s, _, win, cx| {
            s.show_results(win, cx)
        }))
        .separator()
        .item(item("search.results.copy", "", |s, i, _, cx| {
            let path = s.full_path(&s.results.hits[i]);
            cx.write_to_clipboard(ClipboardItem::new_string(path));
        }))
        .item(item("search.results.copy_all", "", |s, _, _, cx| {
            let paths = s
                .visible_hits()
                .map(|hit| s.full_path(hit))
                .collect::<Vec<_>>()
                .join(CLIPBOARD_NEWLINE);
            cx.write_to_clipboard(ClipboardItem::new_string(paths));
        }))
        .separator()
        .item(item("search.results.remove", "", |s, i, _, cx| {
            s.remove_result(i, cx)
        }))
    }

    fn result_bar(&self, view: &SearchResultsView, cx: &Context<Self>) -> Div {
        let hint = view.error.unwrap_or("filter.results_hint");
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .flex_shrink_0()
            .min_h(rems(2.))
            .px_1()
            .gap_1()
            .bg(cx.theme().muted)
            .child(
                div()
                    .min_w(rems(8.))
                    .flex_1()
                    .child(
                        Input::new(&view.filter)
                            .id("result-filter")
                            .small()
                            .cleanable(true)
                            .prefix(Icon::new(assets::IconName::Funnel).small())
                            .aria_label(label("search.results.filter"))
                            .suffix(view.mode.controls(
                                ["result-case", "result-exact", "result-regex"],
                                cx,
                                |s, mode, cx| {
                                    if let Some(view) = &mut s.result_view {
                                        view.mode = mode;
                                        s.update_results(cx);
                                    }
                                },
                            )),
                    )
                    .id("result-filter-field")
                    .tooltip(move |win, cx| Tooltip::new(label(hint)).build(win, cx)),
            )
            .when_some(view.error, |d, error| {
                d.child(
                    div()
                        .id("result-filter-error")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(label(error))
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(label("filter.invalid"))
                        .tooltip(move |win, cx| Tooltip::new(label(error)).build(win, cx)),
                )
            })
            .when(
                view.error.is_none() && view.rows.len() < self.results.hits.len(),
                |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} / {}", view.rows.len(), self.results.hits.len())),
                    )
                },
            )
            .children(
                [
                    (Sort::Name, "search.results.name"),
                    (Sort::Path, "search.results.path"),
                ]
                .map(|(key, id)| {
                    let current = view.sort.filter(|(active, _)| *active == key);
                    let mut text = label(id);
                    if let Some((_, desc)) = current {
                        text.push_str(if desc { " ↓" } else { " ↑" });
                    }
                    Button::new(id)
                        .small()
                        .ghost()
                        .compact()
                        .selected(current.is_some())
                        .label(text)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(v) = &mut s.result_view {
                                v.sort = match current {
                                    None => Some((key, false)),
                                    Some((_, false)) => Some((key, true)),
                                    Some((_, true)) => None,
                                };
                                s.update_results(cx);
                            }
                        }))
                }),
            )
    }

    fn result_filter(
        value: SharedString,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let filter = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("search.results.filter"))
                .default_value(value)
        });
        let events = cx.subscribe(&filter, |s, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                s.update_results(cx);
            }
        });
        (filter, events)
    }

    pub(super) fn rebind_filter(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.result_view {
            (view.filter, view._events) =
                Self::result_filter(view.filter.read(cx).value(), win, cx);
        }
    }

    pub(super) fn render_search_results(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        // Keep the worker's append-only path cheap until the search ends.
        if self.running.is_none() && self.result_view.is_none() && !self.results.hits.is_empty() {
            let (filter, events) = Self::result_filter(SharedString::default(), win, cx);
            self.result_view = Some(SearchResultsView {
                filter,
                mode: FilterMode::default(),
                error: None,
                sort: None,
                rows: (0..self.results.hits.len()).collect(),
                _events: events,
            });
        }
        let list = uniform_list(
            "search-results",
            self.result_count(),
            cx.processor(|s, range: Range<usize>, _, cx| {
                range
                    .map(|row| {
                        let i = s.result_index(row);
                        let path = &s.results.hits[i];
                        let text = result_path(path, &s.root.path, s.root.unix_paths);
                        let selected = s.cursor == Some(i);
                        let owner = cx.weak_entity();
                        let target = path.clone();
                        let full = s.full_path(path);
                        div()
                            .id(("search-result", row))
                            .test_support()
                            .role(Role::Button)
                            .aria_label(text.clone())
                            .h_7()
                            .flex()
                            .items_center()
                            .px_2()
                            .cursor_pointer()
                            .border_l_2()
                            .border_color(cx.theme().transparent)
                            // Keep one tab stop in the virtual list. An input
                            // that still owns focus keeps its own editing menu.
                            .when(selected || (row == 0 && s.cursor.is_none()), |d| {
                                d.track_focus(&s.result_focus)
                                    .focus_visible(|d| d.border_color(cx.theme().ring))
                                    .on_key_down(cx.listener(Self::result_key))
                            })
                            .when(selected, |d| {
                                d.bg(cx.theme().list_active)
                                    .border_color(cx.theme().list_active_border)
                                    .text_color(cx.theme().foreground)
                            })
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
                                    .text_ellipsis_middle()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(text),
                            )
                            .tooltip(move |win, cx| Tooltip::new(full.clone()).build(win, cx))
                            .on_click(cx.listener(move |s, _, win, cx| s.reveal(i, win, cx)))
                            .context_menu(move |menu, _, cx| {
                                let Some(owner) = owner.upgrade() else {
                                    return menu;
                                };
                                owner.update(cx, |s, cx| s.result_actions(i, &target, menu, cx))
                            })
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .flex()
            .flex_col()
            .size_full()
            .when_some(self.result_view.as_ref(), |d, v| {
                d.child(self.result_bar(v, cx))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{FilterMode, PathBuf, rows};

    #[test]
    fn result_masks_match_names_and_explicit_paths_with_either_separator() {
        let hits = [
            PathBuf::from("/base/sub/result.TXT"),
            PathBuf::from(r"C:\Program Files\app\result.txt.gz"),
            PathBuf::from("/base/report.rs"),
        ];
        let select = |mask, mode| rows(&hits, mask, mode, None).unwrap();
        let partial = FilterMode::default();
        let exact = FilterMode::EXACT;
        let regex = FilterMode {
            regex: true,
            ..partial
        };
        assert_eq!(select("", partial), [0, 1, 2]);
        assert_eq!(select("result.txt", partial), [0, 1]);
        assert_eq!(select("result.txt", exact), [0]);
        assert!(select("sub", partial).is_empty());
        assert_eq!(select("sub/", partial), [0]);
        assert_eq!(select("sub/*.txt", exact), [0]);
        assert_eq!(select(r"Program Files\app\*.txt", partial), [1]);
        assert!(select(r"app\*.txt", exact).is_empty());
        assert_eq!(select("*.txt|app/", partial), [0]);
        assert_eq!(select(r"^result\.txt$", regex), [0]);
        assert_eq!(select(r"^C:\\Program Files\\app\\result.*", regex), [1]);
        assert_eq!(rows(&hits, "[", regex, None), Err("search.error.bad_mask"));
    }
}
