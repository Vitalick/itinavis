use super::*;
use crate::search_bar::{SearchBar, SearchEvent, Source};
use gpui_kit::base::input::RangeDecorationCollection;

pub(super) struct PreviewSearch {
    pub(super) bar: Entity<SearchBar>,
    pub(super) editor: Entity<EditorState>,
    pub(super) formatted: bool,
    marks: RangeDecorationCollection,
}

impl PreviewPane {
    pub fn can_find_text(&self) -> bool {
        self.can_edit()
    }

    pub fn find_open(&self) -> bool {
        self.text.find.is_some()
    }

    pub fn toggle_find(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.close_find(win, cx) {
            self.find_text(win, cx);
        }
    }

    pub(super) fn dismiss_find(&mut self, cx: &mut Context<Self>) {
        if let Some(find) = self.text.find.take() {
            find.marks.dispose(cx);
            cx.emit(EditabilityChanged);
            cx.notify();
        }
    }

    pub(super) fn close_find(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(find) = &self.text.find else {
            return false;
        };
        if !find.formatted {
            win.focus(&find.editor.focus_handle(cx), cx);
        } else if let Some(input) = &self.text.search {
            win.focus(&input.focus_handle(cx), cx);
        }
        self.dismiss_find(cx);
        true
    }

    // Present the filtered, ordered rows as selectable, searchable text while
    // Find is open. Leave the original grid, folds and scroll position intact.
    fn formatted_text(&mut self, cx: &App) -> Option<String> {
        let Content::Ready {
            document: Some(Ok(doc)),
            ..
        } = &self.content
        else {
            return None;
        };
        if self.text.mode != Mode::Formatted || doc.web.is_some() {
            return None;
        }
        let query = self.text.search.as_ref()?.read(cx).value();
        if let Some(table) = &doc.table {
            let mut rows = vec![
                table
                    .columns
                    .iter()
                    .map(|col| col.title.as_str())
                    .collect::<Vec<_>>()
                    .join("\t"),
            ];
            for &index in self.text.table.visible(table, &query) {
                rows.push(table.cells[index].join("\t"));
            }
            return Some(rows.join("\n"));
        }
        let rows = doc.matching(&query, &self.text.collapsed);
        Some(
            rows.into_iter()
                .map(|index| &doc.rows[index])
                .filter(|row| !self.text.show_outline || matches!(row.style, Style::Heading(_)))
                .map(|row| row.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    pub fn find_text(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_find_text() {
            return;
        }
        if self.text.find.is_none() {
            let formatted_text = self.formatted_text(cx);
            let formatted = formatted_text.is_some();
            let editor = if let Some(text) = formatted_text {
                cx.new(|cx| {
                    EditorState::new(win, cx)
                        .searchable(false)
                        .soft_wrap(true)
                        .default_value(text)
                })
            } else if let Some(editor) = self
                .text
                .web
                .search_editor(self.text.mode, win, cx)
                .or(self.text.editor.as_ref())
            {
                editor.clone()
            } else {
                return;
            };
            let state = editor.read(cx);
            let source = Source {
                text: state.value(),
                selection: state
                    .selections()
                    .into_iter()
                    .map(|(range, _)| range)
                    .filter(|range| !range.is_empty())
                    .collect(),
                language: self.text.syntax.filter(|_| !formatted).map(|s| s.token),
            };
            let bar = cx.new(|cx| SearchBar::new(source, false, false, win, cx));
            let marks = editor.update(cx, |state, cx| {
                state.create_range_decorations_collection(Vec::new(), cx)
            });
            cx.subscribe_in(&bar, win, |pane, bar, event: &SearchEvent, win, cx| {
                let Some(find) = pane.text.find.as_ref().filter(|s| &s.bar == bar) else {
                    return;
                };
                match event {
                    SearchEvent::Close => {
                        pane.close_find(win, cx);
                    }
                    SearchEvent::Results { reveal } => {
                        let ranges = bar.read(cx).decorations(cx);
                        find.marks.set(ranges, cx);
                        if *reveal && let Some(range) = bar.read(cx).current().cloned() {
                            find.editor
                                .update(cx, |state, cx| state.set_selected_range(range, cx));
                        }
                    }
                    SearchEvent::Replace(_) => {}
                }
            })
            .detach();
            self.text.find = Some(PreviewSearch {
                bar,
                editor,
                marks,
                formatted,
            });
            cx.emit(EditabilityChanged);
            cx.notify();
        }
        if let Some(find) = &self.text.find {
            find.bar.update(cx, |bar, cx| bar.open(false, win, cx));
        }
    }
}
