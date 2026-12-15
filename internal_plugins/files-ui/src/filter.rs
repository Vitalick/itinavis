use super::*;
use gpui_kit::component::{
    input::{Input, InputEvent, InputState},
    menu::DropdownMenu,
};

pub(super) struct Bar {
    field: Entity<InputState>,
    previous: Option<FocusHandle>,
    _events: Subscription,
    draft: Option<Draft>,
}

// Intermediate patterns (for example "a" on the way to "a*") must not
// permanently lose the cursor or marks that match the final pattern.
struct Draft {
    folder: PathBuf,
    cursor: Option<PathBuf>,
    marks: HashSet<PathBuf>,
}

// Retry only the most recent star, one Unicode character further each time.
fn matches(mask: &str, name: &str) -> bool {
    let mut pattern = mask.chars();
    let mut text = name.chars();
    let mut star = None;
    while !text.as_str().is_empty() {
        match pattern.next() {
            Some('*') => star = Some((pattern.clone(), text.clone())),
            Some('?') => {
                text.next();
            }
            token => {
                if let (Some(a), Some(b)) = (token, text.next())
                    && (a == b
                        || a.to_lowercase().eq(b.to_lowercase())
                        || a.to_uppercase().eq(b.to_uppercase()))
                {
                    continue;
                }
                let Some((tail, rest)) = &mut star else {
                    return false;
                };
                rest.next();
                text = rest.clone();
                pattern = tail.clone();
            }
        }
    }
    pattern.all(|ch| ch == '*')
}

impl FilePane {
    pub fn filter(&self) -> &str {
        &self.mask
    }

    pub fn set_filter(&mut self, mask: &str, cx: &mut Context<Self>) {
        self.set_mask(mask.trim().to_owned().into(), cx);
    }

    pub fn invert_marks(&mut self, cx: &mut Context<Self>) {
        self.change_marks("*", None, cx);
    }

    pub fn mark_mask(&mut self, mask: &str, mark: bool, cx: &mut Context<Self>) {
        self.change_marks(mask.trim(), Some(mark), cx);
    }

    fn change_marks(&mut self, mask: &str, mark: Option<bool>, cx: &mut Context<Self>) {
        self.interrupt_navigation(cx);
        if !self.ready() || mask.is_empty() {
            return;
        }
        self.gestures = Default::default();
        for entry in &self.entries {
            if entry.kind == Kind::Other
                || !matches(
                    mask,
                    &entry.path.file_name().unwrap_or_default().to_string_lossy(),
                )
            {
                continue;
            }
            if mark.unwrap_or_else(|| !self.marked.contains(&entry.path)) {
                self.marked.insert(entry.path.clone());
            } else {
                self.marked.remove(&entry.path);
            }
        }
        self.refresh_marked();
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }

    /// Remove the pane's mask without rereading the directory.
    pub fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.set_mask(SharedString::default(), cx);
    }

    pub(super) fn set_mask(&mut self, mask: SharedString, cx: &mut Context<Self>) {
        if self.filter_bar.take().is_some() {
            cx.notify();
        }
        self.remember_mask(mask.clone());
        self.apply_mask(mask, cx);
    }

    fn remember_mask(&mut self, mask: SharedString) {
        if !mask.is_empty() {
            self.masks.retain(|m| *m != mask);
            self.masks.push_front(mask);
            self.masks.truncate(32);
        }
    }

    fn apply_mask(&mut self, mask: SharedString, cx: &mut Context<Self>) {
        if self.mask == mask {
            return;
        }
        self.interrupt_navigation(cx);
        let mut cursor = self.current().map(|e| e.path.clone());
        if let Some(bar) = &mut self.filter_bar {
            let draft = bar.draft.get_or_insert_with(|| Draft {
                folder: self.folder.path.clone(),
                cursor: cursor.clone(),
                marks: HashSet::new(),
            });
            if draft.folder == self.folder.path {
                self.marked.extend(draft.marks.drain());
                cursor.clone_from(&draft.cursor);
            }
        }
        self.mask = mask;
        self.side.filter_columns(&self.mask, self.options);
        self.refilter(cursor, cx);
    }

    pub(super) fn refilter(&mut self, restore: Option<PathBuf>, cx: &mut Context<Self>) {
        self.entries.append(&mut self.hidden);
        if !self.mask.is_empty()
            || !self.options.show_hidden
            || !self.options.show_system
            || !self.options.show_dots
        {
            self.hidden.extend(
                self.entries
                    .extract_if(.., |e| !visible(e, &self.mask, self.options)),
            );
        }
        if !self.marked.is_empty() {
            let mut previous = std::mem::take(&mut self.marked);
            self.marked.extend(
                self.entries
                    .iter()
                    .filter(|e| e.kind != Kind::Other)
                    .filter_map(|e| previous.take(&e.path)),
            );
            if let Some(draft) = self.filter_bar.as_mut().and_then(|b| b.draft.as_mut())
                && draft.folder == self.folder.path
            {
                draft.marks = previous;
            }
        }
        self.refresh_marked();
        if let Some(map) = self.map.as_mut() {
            map.update(&self.entries, self.options);
        }
        self.order();
        if !self.on_parent() || restore.is_some() {
            self.selected = restore
                .and_then(|path| self.entries.iter().position(|e| e.path == path))
                .or_else(|| (!self.entries.is_empty()).then_some(0))
                .map(Row::Entry)
                .or_else(|| self.can_parent().then_some(Row::Parent));
        }
        self.scroll_to_cursor();
        // Filtering can replace the selected path without changing its row index.
        self.preview_folder(cx);
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }

    /// Open or refocus the filter on this pane, keeping it visible after Enter.
    pub fn edit_filter(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.interrupt_navigation(cx);
        if self.is_computer() {
            return;
        }
        cx.emit(PaneEvent::Activate);
        if self.filter_bar.is_none() {
            self.init_filter(win, cx);
        }
        if let Some(bar) = &mut self.filter_bar {
            if !bar.field.focus_handle(cx).is_focused(win) {
                bar.previous = win.focused(cx);
            }
            bar.field.update(cx, |f, cx| {
                f.focus(win, cx);
                f.select_all(win, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn init_filter(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| {
            InputState::new(win, cx)
                .default_value(self.mask.clone())
                .placeholder(format!("{}  *.txt", label("filter")))
        });
        let events =
            cx.subscribe_in(
                &field,
                win,
                |pane, field, event: &InputEvent, win, cx| match event {
                    InputEvent::Focus => cx.emit(PaneEvent::Activate),
                    InputEvent::Change => pane.apply_mask(field.read(cx).value(), cx),
                    InputEvent::PressEnter { .. } => pane.finish_filter(false, win, cx),
                    InputEvent::Blur => {
                        pane.commit_filter();
                        cx.notify();
                    }
                },
            );
        self.filter_bar = Some(Bar {
            field,
            previous: win.focused(cx),
            _events: events,
            draft: None,
        });
    }

    fn commit_filter(&mut self) {
        if let Some(bar) = &mut self.filter_bar
            && bar.draft.take().is_some()
        {
            self.remember_mask(self.mask.clone());
        }
    }

    fn finish_filter(&mut self, clear: bool, win: &mut Window, cx: &mut Context<Self>) {
        if clear {
            self.apply_mask(SharedString::default(), cx);
        } else {
            self.commit_filter();
        }
        if let Some(bar) = &self.filter_bar {
            if let Some(previous) = &bar.previous {
                win.focus(previous, cx);
            } else {
                win.blur(cx);
            }
        }
        if self.mask.is_empty() {
            self.filter_bar = None;
        }
        cx.notify();
    }

    pub(super) fn filter_row(&self, cx: &Context<Self>) -> Option<Div> {
        let bar = self.filter_bar.as_ref().filter(|_| !self.is_computer())?;
        let visible = self.entries.len();
        Some(
            div()
                .h_8()
                .flex()
                .flex_shrink_0()
                .items_center()
                .min_w_0()
                .gap_1()
                .px_1()
                .bg(cx.theme().muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        // The surrounding file list otherwise takes focus from the input.
                        cx.emit(PaneEvent::Activate);
                        cx.stop_propagation();
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .capture_key_down(cx.listener(|pane, event: &KeyDownEvent, win, cx| {
                            let key = &event.keystroke;
                            let primary = key.modifiers.control || key.modifiers.secondary(cx);
                            if key.key == "escape" || (primary && key.key == "f10") {
                                pane.finish_filter(true, win, cx);
                            } else if primary && key.key == "f12" {
                                pane.edit_filter(win, cx);
                            } else {
                                return;
                            }
                            win.prevent_default();
                            cx.stop_propagation();
                        }))
                        .child(
                            Input::new(&bar.field)
                                .cleanable(true)
                                .id("filter-mask")
                                .small()
                                .aria_label(label("filter"))
                                .prefix(Icon::new(assets::IconName::Funnel).small())
                                .suffix(
                                    div()
                                        .id("filter-count")
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .aria_label(format!("{} {visible}", label("items")))
                                        .child(visible.to_string()),
                                ),
                        )
                        .id("filter-field")
                        .tooltip(|win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(label("mask_hint"))
                                .build(win, cx)
                        }),
                )
                .when(!self.masks.is_empty(), |d| {
                    let field = bar.field.clone();
                    let masks = self.masks.clone();
                    d.child(
                        Button::new("filter-history")
                            .small()
                            .ghost()
                            .icon(assets::IconName::ChevronDown)
                            .tooltip(label("recent_masks"))
                            .accessibility_label(label("recent_masks"))
                            .dropdown_menu(move |mut menu, _, _| {
                                for mask in &masks {
                                    let field = field.clone();
                                    let mask = mask.clone();
                                    menu = menu.item(PopupMenuItem::new(mask.clone()).on_click(
                                        move |_, win, cx| {
                                            field.update(cx, |f, cx| {
                                                f.replace_all(mask.clone(), win, cx);
                                                f.focus(win, cx);
                                            });
                                        },
                                    ));
                                }
                                menu.scrollable(true)
                            }),
                    )
                })
                .child(
                    Button::new("clear-filter")
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .accessibility_label(label("clear_filter"))
                        .tooltip(format!(
                            "{}  {}",
                            label("clear_filter"),
                            itinavis::shortcut("Ctrl+F10")
                        ))
                        .on_click(
                            cx.listener(|pane, _, win, cx| pane.finish_filter(true, win, cx)),
                        ),
                ),
        )
    }
}

pub(super) fn visible(entry: &Entry, mask: &str, options: PaneOptions) -> bool {
    (options.show_hidden || !entry.hidden)
        && (options.show_system || !entry.system)
        && (options.show_dots
            || !cfg!(windows)
            || !entry
                .path
                .file_name()
                .is_some_and(|s| s.as_encoded_bytes().starts_with(b".")))
        && (mask.is_empty()
            || matches(
                mask,
                &entry.path.file_name().unwrap_or_default().to_string_lossy(),
            ))
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn masks_match_whole_names_and_count_unicode_characters() {
        assert!(matches("*", ""));
        assert!(matches("??.txt", "Я🦀.TXT"));
        assert!(!matches("?.txt", "Я🦀.txt"));
        assert!(matches("a**b*cd?*", "a---bbbcdef"));
        assert!(!matches("a**b*cd?*", "a----bcd"));
        assert!(!matches("abc", "xabc"));
        assert!(matches("[a].*", "[a].md"));
        assert!(matches("*?*.rs", "\n.rs"));
    }
}
