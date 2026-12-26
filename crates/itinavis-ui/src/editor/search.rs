use super::*;
use crate::search_bar::{SearchBar, SearchEvent, Source};
use gpui_kit::base::input::{RangeDecoration, RangeDecorationCollection, RangeDecorationStyle};

pub(super) struct EditorSearch {
    pub(super) bar: Entity<SearchBar>,
    input: Entity<EditorState>,
    marks: RangeDecorationCollection,
}

impl EditorTab {
    pub(super) fn dismiss_comparison_search(&mut self) {
        if self.search.as_ref().is_some_and(|s| s.input != self.input) {
            self.search = None;
        }
    }
    fn source(&self, input: &Entity<EditorState>, cx: &App) -> Source {
        let state = input.read(cx);
        let text = state.value();
        let language = self
            .doc
            .file()
            .and_then(|file| itinavis_viewer_ui::search_language(&file.path, &text));
        Source {
            text,
            language,
            selection: state
                .selections()
                .into_iter()
                .map(|(r, _)| r)
                .filter(|r| !r.is_empty())
                .collect(),
        }
    }
}

impl Documents {
    pub(crate) fn can_replace(&self) -> bool {
        !self.busy
            && self.preview.is_none()
            && self.tabs.get(self.active).is_some_and(EditorTab::writable)
    }

    pub(crate) fn menu_search(&mut self, replace: bool, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(preview) = &self.preview {
            if !replace {
                preview.update(cx, |pane, cx| pane.find_text(win, cx));
            }
        } else if !replace || self.can_replace() {
            self.open_search(false, replace, win, cx);
        }
    }

    pub(super) fn document_changed(&mut self, input: &Entity<EditorState>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.input == *input) else {
            return;
        };
        if let Some(search) = tab.search.as_ref().filter(|s| s.input == *input) {
            let mut source = tab.source(input, cx);
            let previous = search.bar.read(cx).source();
            if previous.text == source.text {
                return;
            }
            // Never silently broaden a selection-only search after an external edit.
            source.selection = previous.selection.clone();
            search
                .bar
                .update(cx, |bar, cx| bar.update_source(source, false, cx));
        }
        self.notice.clear();
    }

    pub(super) fn search_key(
        &mut self,
        ev: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if win.has_active_dialog(cx) || self.preview.is_some() {
            return false;
        }
        let key = &ev.keystroke;
        let mods = key.modifiers;
        if !mods.alt && mods.secondary(cx) {
            match key.key.as_str() {
                "f" => {
                    self.open_search(false, mods.shift, win, cx);
                    return true;
                }
                "r" if !mods.shift => {
                    self.menu_search(true, win, cx);
                    return true;
                }
                "h" if !cx.platform_info().is_mac() => {
                    self.open_search(false, true, win, cx);
                    return true;
                }
                _ => {}
            }
        }
        let Some(search) = &self.tabs[self.active].search else {
            return false;
        };
        if key.key == "f3" {
            search
                .bar
                .update(cx, |bar, cx| bar.navigate(mods.shift, cx));
            return true;
        }
        if key.key == "escape" && search.input.focus_handle(cx).is_focused(win) {
            self.close_search(win, cx);
            return true;
        }
        false
    }

    fn close_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = self.tabs[self.active].search.take() {
            search.marks.dispose(cx);
            win.focus(&search.input.focus_handle(cx), cx);
            cx.notify();
        }
    }

    pub(super) fn open_search(
        &mut self,
        regex: bool,
        replace: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.preview.is_some() || win.has_active_dialog(cx) {
            return;
        }
        let tab = &mut self.tabs[self.active];
        let input = tab
            .compare
            .as_ref()
            .filter(|(other, _)| other.focus_handle(cx).is_focused(win))
            .map_or_else(|| tab.input.clone(), |(other, _)| other.clone());
        let writable = tab.writable() && input == tab.input;
        if let Some(search) = &tab.search
            && search.input != input
        {
            search.marks.dispose(cx);
            tab.search = None;
        }
        if tab.search.is_none() {
            let source = tab.source(&input, cx);
            let bar = cx.new(|cx| SearchBar::new(source, false, writable, win, cx));
            cx.subscribe_in(&bar, win, Self::search_event).detach();
            let marks = input.update(cx, |s, cx| {
                s.create_range_decorations_collection(Vec::new(), cx)
            });
            tab.search = Some(EditorSearch { input, bar, marks });
        }
        let search = tab.search.as_ref().unwrap();
        search
            .bar
            .update(cx, |bar, cx| bar.open(Some(regex), replace, win, cx));
        cx.notify();
    }

    fn search_event(
        &mut self,
        bar: &Entity<SearchBar>,
        event: &SearchEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((ix, tab)) = self
            .tabs
            .iter()
            .enumerate()
            .find(|(_, tab)| tab.search.as_ref().is_some_and(|s| &s.bar == bar))
        else {
            return;
        };
        let input = &tab.search.as_ref().unwrap().input;
        let state = bar.read(cx);
        match event {
            SearchEvent::Close if self.active == ix => self.close_search(win, cx),
            SearchEvent::Results { reveal } => {
                let mut hits = Vec::new();
                for hit in state.hits() {
                    let current = state.current() == Some(hit);
                    let excluded = state.excluded(hit);
                    let mark = RangeDecoration::new(hit.clone());
                    if !excluded {
                        let fill = if current {
                            cx.theme().primary.opacity(0.42)
                        } else {
                            cx.theme().warning.opacity(0.32)
                        };
                        hits.push(
                            mark.clone()
                                .with_color(fill)
                                .with_style(RangeDecorationStyle::Fill),
                        );
                    }
                    if current || excluded {
                        hits.push(mark.with_color(if excluded {
                            cx.theme().muted_foreground
                        } else {
                            cx.theme().primary
                        }));
                    }
                }
                let range = state.current().cloned();
                tab.search.as_ref().unwrap().marks.set(hits, cx);
                input.update(cx, |s, cx| {
                    if *reveal && let Some(range) = range {
                        s.set_selected_range(range, cx);
                    }
                });
            }
            SearchEvent::Replace(change)
                if self.active == ix
                    && !self.busy
                    && tab.writable()
                    && input == &tab.input
                    && input.read(cx).value() == state.source().text =>
            {
                input.update(cx, |s, cx| s.replace_all(change.text.clone(), win, cx));
                bar.update(cx, |bar, cx| bar.applied(change, cx));
                self.notice = format!(
                    "{} · {}",
                    label("editor.search.replacements"),
                    change.edits.len()
                );
                cx.notify();
            }
            _ => {}
        }
    }
}
