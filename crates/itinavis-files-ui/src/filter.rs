use super::*;
use gpui_kit::component::{
    WindowExt,
    dialog::DialogButtonProps,
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
};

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
        if self.mask == mask {
            return;
        }
        if !mask.is_empty() {
            self.masks.retain(|m| *m != mask);
            self.masks.push_front(mask.clone());
            self.masks.truncate(32);
        }
        self.mask = mask;
        self.side.filter_columns(&self.mask, self.options);
        self.refilter(self.current().map(|e| e.path.clone()), cx);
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

    /// Edit this pane's filename mask. Confirming an empty field shows all names again.
    pub fn filter_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        let trigger = window.focused(cx);
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx).default_value(self.mask.clone());
            field.select_all(window, cx);
            field
        });
        let focus = field.clone();
        let pane = cx.weak_entity();
        let masks = self.masks.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let field = field.clone();
            let pane = pane.clone();
            let trigger = trigger.clone();
            let input = div()
                .flex()
                .gap_2()
                .items_center()
                .child(
                    div().min_w_0().flex_1().child(
                        Input::new(&field)
                            .id("filter-mask")
                            .cleanable(true)
                            .aria_label(label("filter")),
                    ),
                )
                .when(!masks.is_empty(), |d| {
                    let field = field.clone();
                    let masks = masks.clone();
                    d.child(
                        Button::new("filter-history")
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
                                                f.set_value(mask.clone(), win, cx)
                                            });
                                        },
                                    ));
                                }
                                menu.scrollable(true)
                            }),
                    )
                });
            dialog
                .confirm()
                .title(label("filter"))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(label("apply_filter"))
                        .cancel_text(label("cancel")),
                )
                .child(input)
                .child(div().text_sm().child(label("mask_hint")))
                .on_ok(move |_, win, cx| {
                    let mask = field.read(cx).value();
                    let _ = pane.update(cx, |p, cx| p.set_mask(mask, cx));
                    // Enter can leave focus on the removed input when motion is reduced.
                    if let Some(trigger) = trigger.clone() {
                        win.defer(cx, move |win, cx| win.focus(&trigger, cx));
                    }
                    true
                })
        });
        window.on_next_frame(move |win, cx| focus.update(cx, |f, cx| f.focus(win, cx)));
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
