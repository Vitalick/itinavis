use super::*;
use itinavis_terminal::history::History;
use itinavis_viewer_ui::search_bar::{SearchBar, SearchEvent, Source};

#[derive(Default)]
pub(super) struct Search {
    pub(super) bar: Option<Entity<SearchBar>>,
    pub(super) visible: bool,
    snapshot: History,
    refresh: Option<Task<()>>,
}

impl Shell {
    pub(crate) fn files_shortcut(mac: bool) -> &'static str {
        if mac { "Ctrl+Shift+F" } else { "Ctrl+Shift+H" }
    }

    pub(crate) fn find_shortcut(mac: bool) -> &'static str {
        if mac { "Ctrl+F" } else { "Ctrl+Shift+F" }
    }

    pub(crate) fn find_open(&self) -> bool {
        self.search.visible && !self.locked()
    }

    pub(crate) fn toggle_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.find_open() {
            self.close_search(win, cx);
        } else {
            self.open_search(win, cx);
        }
    }

    fn close_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.search.visible = false;
        self.search.refresh = None;
        self.search.snapshot = History::default();
        if let Some(bar) = &self.search.bar {
            bar.update(cx, |bar, _| bar.suspend());
        }
        win.focus(&self.focus, cx);
        gpui_kit::App::notify(cx, self.owner.entity_id());
        cx.notify();
    }

    pub(crate) fn open_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if !self.search.visible {
            self.search.visible = true;
            let source = self.history_source(true, cx);
            if let Some(bar) = &self.search.bar {
                bar.update(cx, |bar, cx| bar.update_source(source, true, cx));
            } else {
                let bar = cx.new(|cx| SearchBar::new(source, true, false, win, cx));
                cx.subscribe_in(&bar, win, |shell, bar, event: &SearchEvent, win, cx| {
                    if shell.search.bar.as_ref() != Some(bar)
                        || !shell.search.visible
                        || shell.locked()
                    {
                        return;
                    }
                    match event {
                        SearchEvent::Close => shell.close_search(win, cx),
                        SearchEvent::Results { reveal: true } => {
                            if let Some(hit) = bar.read(cx).current() {
                                let before = shell.parser.screen().scrollback();
                                shell
                                    .search
                                    .snapshot
                                    .reveal(shell.parser.screen_mut(), hit.start);
                                // The grid selection is viewport-relative. The bar keeps
                                // its document offsets even when it leaves the viewport.
                                if shell.parser.screen().scrollback() != before {
                                    shell.pointer.selected = None;
                                }
                            }
                        }
                        _ => {}
                    }
                    cx.notify();
                })
                .detach();
                self.search.bar = Some(bar);
            }
        }
        let bar = self.search.bar.as_ref().unwrap();
        bar.update(cx, |bar, cx| bar.open(false, win, cx));
        gpui_kit::App::notify(cx, self.owner.entity_id());
        cx.notify();
    }

    fn history_source(&mut self, opening: bool, cx: &App) -> Source {
        let snapshot = History::capture(self.parser.screen_mut());
        let selection = if opening {
            self.pointer
                .selected
                .map(|s| snapshot.selection(self.parser.screen(), s))
                .unwrap_or_default()
        } else {
            // Search navigation can scroll the original selection out of view.
            // Retain its offsets only while the selected bytes still exist.
            self.search
                .bar
                .as_ref()
                .map(|bar| {
                    let source = bar.read(cx).source();
                    source
                        .selection
                        .iter()
                        .filter(|r| {
                            source.text.get((*r).clone())
                                == snapshot.searchable_text().get((*r).clone())
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        };
        let text = snapshot.searchable_text().to_owned().into();
        self.search.snapshot = snapshot;
        Source {
            text,
            selection,
            language: None,
        }
    }

    pub(super) fn search_selection_changed(&mut self, cx: &mut Context<Self>) {
        if !self.search.visible {
            return;
        }
        self.search.refresh = None;
        let source = self.history_source(true, cx);
        if let Some(bar) = &self.search.bar {
            bar.update(cx, |bar, cx| bar.update_source(source, false, cx));
        }
    }

    pub(super) fn refresh_search(&mut self, resized: bool, cx: &mut Context<Self>) {
        if !self.search.visible {
            return;
        }
        if resized {
            self.search.refresh = None;
            self.refresh_snapshot(true, cx);
        } else if self.search.refresh.is_none() {
            // Coalesce PTY bursts instead of copying the scrollback for every packet.
            self.search.refresh = Some(cx.spawn(async move |owner, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(120))
                    .await;
                let _ = owner.update(cx, |shell, cx| {
                    shell.search.refresh = None;
                    shell.refresh_snapshot(false, cx);
                });
            }));
        }
    }

    fn refresh_snapshot(&mut self, reveal: bool, cx: &mut Context<Self>) {
        let source = self.history_source(false, cx);
        if let Some(bar) = &self.search.bar {
            if bar.read(cx).source().text != source.text {
                bar.update(cx, |bar, cx| bar.update_source(source, reveal, cx));
            } else if reveal && let Some(hit) = bar.read(cx).current() {
                self.search
                    .snapshot
                    .reveal(self.parser.screen_mut(), hit.start);
            }
        }
        cx.notify();
    }

    pub(super) fn find_again(&mut self, backward: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || self.search.bar.is_none() {
            return;
        }
        if !self.search.visible {
            self.open_search(win, cx);
        }
        if let Some(bar) = &self.search.bar {
            bar.update(cx, |bar, cx| bar.navigate(backward, cx));
        }
    }

    pub(super) fn search_marks(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        if !self.search.visible {
            return None;
        }
        let bar = self.search.bar.as_ref()?.read(cx);
        let marks = self
            .search
            .snapshot
            .highlights(self.parser.screen(), bar.hits());
        let current = bar.current().and_then(|hit| {
            bar.hits()
                .binary_search_by_key(&hit.start, |r| r.start)
                .ok()
        });
        let grid = self.pointer.grid.clone();
        let other = cx.theme().warning;
        let active = cx.theme().primary;
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, win, _| {
                    let grid = grid.get();
                    let cell = px(grid.width);
                    let line = px(grid.height);
                    for mark in marks {
                        let origin = bounds.origin
                            + point(
                                cell * f32::from(mark.columns.start),
                                line * f32::from(mark.row),
                            );
                        let width = cell * mark.columns.len() as f32;
                        let current = Some(mark.index) == current;
                        let color = if current {
                            active.opacity(0.48)
                        } else {
                            other.opacity(0.32)
                        };
                        win.paint_quad(fill(Bounds::new(origin, size(width, line)), color));
                        if current {
                            win.paint_quad(fill(
                                Bounds::new(
                                    origin + point(px(0.), line - px(2.)),
                                    size(width, px(2.)),
                                ),
                                active,
                            ));
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        )
    }

    fn copy_history(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let history = History::capture(self.parser.screen_mut());
        cx.write_to_clipboard(ClipboardItem::new_string(history.text()));
    }

    pub(super) fn clear_history(&mut self, cx: &mut Context<Self>) {
        if self.locked() || self.parser.screen().alternate_screen() {
            return;
        }
        // Preserve the live screen, cursor, bracketed paste and input modes.
        self.parser.screen_mut().set_scrollback(0);
        let state = self.parser.screen().state_formatted();
        let (rows, cols) = self.parser.screen().size();
        let directory = std::mem::take(self.parser.callbacks_mut());
        self.parser = vt100::Parser::new_with_callbacks(rows, cols, self.scrollback, directory);
        self.parser.process(&state);
        self.display.invalidate();
        self.search = Search::default();
        self.pointer.selected = None;
        cx.notify();
    }

    pub(super) fn history_menu(
        menu: gpui_kit::component::menu::PopupMenu,
        owner: &WeakEntity<Self>,
        alternate: bool,
        mac: bool,
    ) -> gpui_kit::component::menu::PopupMenu {
        let find = owner.clone();
        let copy = owner.clone();
        let clear = owner.clone();
        menu.separator()
            .item(
                shortcut_item("terminal.history.find", Self::find_shortcut(mac)).on_click(
                    move |_, win, cx| {
                        let _ = find.update(cx, |s, cx| s.open_search(win, cx));
                    },
                ),
            )
            .item(
                PopupMenuItem::new(label("terminal.history.copy"))
                    .icon(crate::assets::IconName::Copy)
                    .on_click(move |_, _, cx| {
                        let _ = copy.update(cx, |s, cx| s.copy_history(cx));
                    }),
            )
            .item(
                PopupMenuItem::new(label("terminal.history.clear"))
                    .icon(crate::assets::IconName::Trash)
                    .disabled(alternate)
                    .on_click(move |_, _, cx| {
                        let _ = clear.update(cx, |s, cx| s.clear_history(cx));
                    }),
            )
    }
}
