use super::*;
use gpui_kit::{
    component::{
        Selectable,
        input::{Editor, EditorState, InputEvent, InputState},
        menu::PopupMenuItem,
        resizable::{ResizableState, h_resizable, resizable_panel, v_resizable},
        scroll::{ScrollableElement, ScrollbarAxis},
    },
    prelude::FluentBuilder,
};
use itinavis_ui_components::{DropdownMenu, Input};
use itinavis_viewer::document::{Kind, Row, Style};
use std::{collections::BTreeSet, path::Path};

mod grid;
mod syntax;
pub use syntax::search::{SearchRegion, search_regions};
mod table;
#[cfg(test)]
mod tests;
mod web;

fn editor_format(path: &Path) -> Format {
    ViewerPlugin::syntax_for_file(path).map_or(Format::Text, |token| {
        Format::Syntax(Syntax::Language(token.to_owned()))
    })
}

pub fn search_language(path: &Path, text: &str) -> Option<&'static str> {
    syntax::Language::for_format(&editor_format(path))
        .or_else(|| syntax::detect(path, text))
        .map(|language| language.token)
}

/// Reuse the preview grammar registry for a complete editable source or diff.
pub fn highlight_editor(path: &Path, editor: &mut EditorState, cx: &mut Context<EditorState>) {
    let text = editor.value();
    let format = editor_format(path);
    if let Some(language) =
        syntax::Language::for_format(&format).or_else(|| syntax::detect(path, &text))
    {
        language.enable(&format, &text, editor, cx);
    } else {
        editor.set_highlighter("text", cx);
    }
}

pub(super) fn source_limit(path: &Path) -> usize {
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    if matches!(
        extension.to_ascii_lowercase().as_str(),
        "js" | "mjs" | "cjs" | "jsx" | "css"
    ) {
        super::media::SOURCE_LIMIT
    } else {
        itinavis_viewer::document::MAX_BYTES
    }
}

pub(super) struct Previous {
    body: SharedString,
    syntax: Option<Syntax>,
    blocks: Option<Box<Document>>,
}

impl Previous {
    pub(super) fn capture(content: &mut Content) -> Option<Self> {
        let Content::Ready {
            format,
            body,
            document,
            ..
        } = content
        else {
            return None;
        };
        let syntax = match format {
            Format::Syntax(syntax) => Some(syntax.clone()),
            _ => None,
        };
        let blocks = if matches!(document, Some(Ok(doc)) if doc.prefix_blocks) {
            document.take().and_then(Result::ok).map(Box::new)
        } else {
            None
        };
        (syntax.is_some() || blocks.is_some()).then(|| Self {
            body: body.clone(),
            syntax,
            blocks,
        })
    }

    fn restore(
        self,
        body: &str,
        document: &mut Option<Result<Document, String>>,
    ) -> Option<Syntax> {
        // A named grammar reparses the entire source. Semantic offsets are
        // valid only for the exact UTF-8 prefix the plugin originally saw.
        if body.starts_with(self.body.as_ref()) {
            if let Some(blocks) = self.blocks {
                *document = Some(Ok(*blocks));
            }
        } else if matches!(self.syntax, Some(Syntax::Tokens { .. })) {
            return None;
        }
        self.syntax
    }
}

pub(super) fn prepare(
    result: &mut Content,
    path: &Path,
    kind: Option<Kind>,
    previous: Option<Previous>,
) {
    if let Content::Request(request) = result {
        request.previous = previous;
        return;
    }
    let Content::Ready {
        format,
        body,
        document,
        truncated,
        ..
    } = result
    else {
        return;
    };
    if *format != Format::Text {
        return;
    }
    let restored = previous.and_then(|p| p.restore(body, document));
    if let Some(kind) = kind
        && document.is_none()
        && (!*truncated || matches!(kind, Kind::Markdown | Kind::Table | Kind::Web))
    {
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        *document = Some(Document::preview(kind, body, ext, *truncated));
    }
    if let Some(syntax) = restored
        .or_else(|| ViewerPlugin::syntax_for_file(path).map(|id| Syntax::Language(id.to_owned())))
    {
        *format = Format::Syntax(syntax);
    }
}

#[derive(Default)]
pub(super) struct TextPreview {
    pub mode: Mode,
    editor: Option<Entity<EditorState>>,
    syntax: Option<syntax::Language>,
    splits: [Option<Entity<ResizableState>>; 2],
    source_cursor: usize,
    source_top: usize,
    source_anchor: Option<(usize, f64)>,
    search: Option<Entity<InputState>>,
    collapsed: BTreeSet<usize>,
    selected_row: Option<usize>,
    scroll: ScrollHandle,
    more: usize,
    show_outline: bool,
    outline_changed: bool,
    highlight_off: bool,
    table: table::TablePreview,
    web: web::WebPreview,
}

impl TextPreview {
    pub(super) fn new(mode: Mode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    /// Keep view choices while rebuilding the editor for an extended source.
    pub(super) fn reload(&mut self) -> Self {
        Self {
            mode: self.mode,
            show_outline: self.show_outline,
            outline_changed: self.outline_changed,
            highlight_off: self.highlight_off,
            source_anchor: self.source_anchor.or(Some((self.source_top, 0.))),
            splits: self.splits.clone(),
            search: self.search.clone(),
            table: self.table.reload(),
            web: self.web.reload(),
            ..Self::default()
        }
    }
}

fn draft(path: &Path, body: SharedString, kind: Option<Kind>) -> Content {
    if body.len() <= media::SOURCE_LIMIT && itinavis_viewer::raster::svg(body.as_bytes()) {
        return media::svg(body);
    }
    let mut view = Content::Ready {
        format: Format::Text,
        body,
        document: None,
        truncated: false,
        fallback: false,
    };
    prepare(&mut view, path, kind, None);
    view
}

impl PreviewPane {
    pub(super) fn initial_text(
        &self,
        path: &Path,
        rule: Option<&itinavis_viewer::document::Rule>,
    ) -> TextPreview {
        let key = Rules::mode_key(rule.map(|r| r.kind), path);
        if let Some(mode) = key.as_deref().and_then(|key| self.rules.last_mode(key)) {
            let mut state = TextPreview::new(mode);
            // Still load the map for the button, but don't replace a remembered
            // source, formatted or split view when the asynchronous read ends.
            state.web.select_generated_source();
            state
        } else {
            TextPreview::new(rule.map_or(Mode::Formatted, |r| r.mode))
        }
    }

    pub fn can_edit(&self) -> bool {
        matches!(
            &self.content,
            Content::Ready {
                format: Format::Text | Format::Syntax(_),
                ..
            }
        )
    }

    /// Preview a complete in-memory draft. Never read or save its backing file.
    pub fn show_draft(
        &mut self,
        file: Option<Location>,
        name: String,
        body: SharedString,
        cx: &mut Context<Self>,
    ) {
        let path = file
            .as_ref()
            .map_or_else(|| std::path::PathBuf::from(&name), |file| file.path.clone());
        let rule = self
            .rules
            .choose(&path, file.as_ref().is_some_and(|f| f.source.is_remote()))
            .cloned();
        let state = self.initial_text(&path, rule.as_ref());
        self.file = file;
        self.size = None;
        self.download_approved = false;
        self.name = name.into();
        self.start(
            move |_| Ok(draft(&path, body, rule.map(|r| r.kind))),
            super::ReadAccess::Automatic,
            cx,
        );
        self.text = state;
    }

    pub fn can_find_text(&self) -> bool {
        self.text.editor.is_some() && self.can_edit()
    }

    pub fn find_text(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_find_text() {
            return;
        }
        if self.text.mode == Mode::Formatted
            && let Some(field) = &self.text.search
        {
            field.update(cx, |s, cx| {
                s.focus(win, cx);
                s.select_all(win, cx);
            });
        } else if let Some(editor) = self
            .text
            .web
            .search_editor(self.text.mode, win, cx)
            .or(self.text.editor.as_ref())
        {
            editor.update(cx, |s, cx| s.open_search(false, cx));
        }
    }

    /// Escape clears the tree filter first. Once empty, the parent can close the preview.
    pub fn clear_tree_filter(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(field) = &self.text.search else {
            return false;
        };
        if !field.focus_handle(cx).is_focused(win) || field.read(cx).value().is_empty() {
            return false;
        }
        field.update(cx, |input, cx| input.set_value("", win, cx));
        true
    }

    // Track logical buffer lines, including when a long line wraps in the narrower pane.
    fn source_changed(&mut self, editor: Entity<EditorState>, cx: &mut Context<Self>) {
        let Content::Ready {
            document: Some(Ok(doc)),
            ..
        } = &self.content
        else {
            return;
        };
        let ed = editor.read(cx);
        let cursor = ed.cursor();
        let top = ed
            .line_height()
            .filter(|&height| height > px(0.))
            .map(|height| {
                let display = (-ed.scroll_y_f64() / f64::from(f32::from(height))) as usize;
                let map = ed.display_map();
                map.display_row_to_buffer_line(
                    display.min(map.display_row_count().saturating_sub(1)),
                )
            })
            .unwrap_or_default();
        let moved = self.text.source_cursor != cursor;
        let scrolled = self.text.source_top != top;
        self.text.source_cursor = cursor;
        self.text.source_top = top;
        if self.text.mode == Mode::Formatted || (!moved && !scrolled) {
            return;
        }
        let caret = ed.cursor_position().line as usize;
        // A selection made from the tree may also scroll the editor. Do not send that
        // scroll back to the tree while the selected source line is still in view.
        if !moved
            && ed
                .visible_row_range()
                .is_some_and(|range| (top..top + range.len()).contains(&caret))
        {
            return;
        }
        let line = 1 + if moved { caret } else { top };
        let query = self
            .text
            .search
            .as_ref()
            .map(|s| s.read(cx).value())
            .unwrap_or_default();
        let matches;
        let visible = if let Some(table) = &doc.table {
            self.text.table.visible(table, &query)
        } else {
            matches = doc.matching(&query, &self.text.collapsed);
            &matches
        };
        // Prefer a containing block, then the closest source line. A folded branch
        // stays folded, and a filter or the outline stays in force.
        let target = visible
            .iter()
            .copied()
            .filter(|&i| !self.text.show_outline || matches!(doc.rows[i].style, Style::Heading(_)))
            .enumerate()
            .min_by_key(|&(_, i)| {
                let row = &doc.rows[i];
                let end = row.end_line.unwrap_or(row.line);
                let distance = row.line.saturating_sub(line).max(line.saturating_sub(end));
                (
                    distance,
                    row.line.abs_diff(line),
                    self.text.selected_row != Some(i),
                    std::cmp::Reverse(row.depth),
                )
            });
        if let Some((position, index)) = target {
            self.text.selected_row = Some(index);
            let page_size = grid::page_size(doc);
            self.text.more = position / page_size * page_size;
            if doc.table.is_some() {
                self.text
                    .table
                    .scroll
                    .scroll_to_item(position, ScrollStrategy::Nearest);
            } else if moved {
                self.text.scroll.scroll_to_item(position % page_size);
            } else {
                self.text.scroll.scroll_to_top_of_item(position % page_size);
            }
            cx.notify();
        }
    }

    fn jump(&mut self, index: usize, cx: &mut Context<Self>) {
        let Content::Ready {
            body,
            document: Some(Ok(doc)),
            ..
        } = &self.content
        else {
            return;
        };
        let Some(row) = doc.rows.get(index) else {
            return;
        };
        let line = row.line.saturating_sub(1);
        if self.text.mode == Mode::Formatted {
            self.text.source_anchor = Some((line, 0.));
        }
        if let Some(editor) = &self.text.editor {
            let mut lines = body.split_inclusive('\n');
            let start = lines.by_ref().take(line).map(str::len).sum::<usize>();
            let end = start
                + lines
                    .take(row.end_line.unwrap_or(row.line).saturating_sub(line))
                    .map(str::len)
                    .sum::<usize>();
            self.text.source_cursor = editor.update(cx, |ed, cx| {
                // Keep the caret on the first line and never focus an invisible editor.
                ed.set_selected_range_with_direction(start..end, true, cx);
                ed.cursor()
            });
        }
        if self.text.show_outline {
            self.text.show_outline = false;
            self.text.outline_changed = true;
            let query = self
                .text
                .search
                .as_ref()
                .map(|s| s.read(cx).value())
                .unwrap_or_default();
            let matches = doc.matching(&query, &self.text.collapsed);
            let target = matches.iter().position(|&i| i == index).unwrap_or_default();
            let page_size = grid::page_size(doc);
            self.text.more = target / page_size * page_size;
            self.text.scroll.scroll_to_top_of_item(target % page_size);
        }
        self.text.selected_row = Some(index);
        cx.notify();
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.remember_mode(Some(mode), cx);
        if self.text.web.select_generated_source() {
            cx.notify();
        }
        if self.text.mode == mode {
            return;
        }
        if self.text.mode != Mode::Source {
            // Text reflows when the divider disappears. Anchor by item, not by pixels.
            self.text
                .scroll
                .scroll_to_top_of_item(self.text.scroll.top_item());
        }
        if self.text.mode != Mode::Formatted
            && let Some(editor) = &self.text.editor
        {
            let ed = editor.read(cx);
            if let Some(visible) = ed.visible_row_range()
                && let Some(height) = ed.line_height().filter(|&h| h > px(0.))
                && let Some(rows) = ed
                    .display_map()
                    .buffer_line_to_display_row_range(visible.start)
            {
                let offset = -ed.scroll_y_f64() / f64::from(f32::from(height)) - rows.start as f64;
                self.text.source_anchor = Some((visible.start, offset.max(0.)));
            }
        }
        self.text.mode = mode;
        cx.notify();
    }

    pub(super) fn render_text_preview(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Content::Ready {
            format,
            body,
            truncated,
            document,
            fallback,
            ..
        } = &self.content
        else {
            unreachable!()
        };
        if self.text.editor.is_none() {
            if let Some(Ok(doc)) = document {
                self.text.show_outline = if self.text.outline_changed {
                    self.text.show_outline
                        && doc
                            .rows
                            .iter()
                            .any(|r| matches!(r.style, Style::Heading(_)))
                } else {
                    doc.outline.open
                };
            }
            self.text.syntax = syntax::Language::for_format(format).or_else(|| {
                self.file
                    .as_ref()
                    .and_then(|file| syntax::detect(&file.path, body))
            });
        }
        let syntax = self.text.syntax;
        let editor = self
            .text
            .editor
            .get_or_insert_with(|| {
                let editor = cx.new(|cx| {
                    let mut state = EditorState::new(win, cx)
                        .line_number(true)
                        .searchable(true)
                        .soft_wrap(true)
                        .default_value(body.clone());
                    if let Some(language) = syntax {
                        language.enable(format, body, &mut state, cx);
                        if self.text.highlight_off {
                            state.set_highlighter("text", cx);
                        }
                    }
                    state
                });
                if matches!(document, Some(Ok(_))) {
                    cx.observe(&editor, Self::source_changed).detach();
                }
                editor
            })
            .clone();
        if self.text.mode != Mode::Formatted
            && let Some((line, offset)) = self.text.source_anchor.take()
        {
            // The new wrapping width is known only after the editor has been laid out.
            self.text.source_top = line;
            let editor = editor.downgrade();
            win.on_next_frame(move |_, cx| {
                let _ = editor.update(cx, |ed, cx| {
                    if let Some(rows) = ed.display_map().buffer_line_to_display_row_range(line)
                        && let Some(height) = ed.line_height()
                    {
                        let row =
                            rows.start as f64 + offset.min(rows.len().saturating_sub(1) as f64);
                        ed.set_scroll_y_f64(-row * f64::from(f32::from(height)), cx);
                    }
                });
            });
        }
        let raw = div().id("preview-body").size_full().child(
            Editor::new(&editor)
                .h(relative(1.))
                .readonly(true)
                .small()
                .font_family(
                    self.rules
                        .text_font
                        .as_deref()
                        .unwrap_or(itinavis_ui_components::CODE_FONT)
                        .to_owned(),
                )
                .font_features(itinavis_ui_components::ligature_features(
                    self.rules.ligatures,
                )),
        );
        let mut header = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .child(div().min_w_0().flex_1().truncate().child(self.name.clone()));
        let mut view = div()
            .size_full()
            .flex()
            .flex_col()
            .text_sm()
            .capture_key_down(cx.listener(|pane, event: &KeyDownEvent, win, cx| {
                let key = &event.keystroke;
                if key.key == "f"
                    && !key.modifiers.shift
                    && !key.modifiers.alt
                    && key.modifiers.secondary(cx)
                {
                    pane.find_text(win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .bg(cx.theme().background);
        if *fallback {
            header = header.child(label("viewer.fallback"));
        }
        if let Some(language) = syntax
            && (self.text.mode == Mode::Both
                || (self.text.mode == Mode::Source && !self.text.web.show_mapped_source)
                || !matches!(document, Some(Ok(_))))
        {
            let enabled = editor.read(cx).language_name().as_ref() == language.token;
            let hint = label(if enabled {
                "editor.syntax.highlight_off"
            } else {
                "editor.syntax.highlight_on"
            });
            let title = language.title(format);
            header = header.child(
                Button::new("preview-highlight")
                    .xsmall()
                    .ghost()
                    .selected(enabled)
                    .label(title.clone())
                    .accessibility_label(format!("{title} · {hint}"))
                    .tooltip(hint)
                    .on_click(cx.listener(move |pane, _, _, cx| {
                        if let Some(editor) = &pane.text.editor {
                            pane.text.highlight_off = enabled;
                            editor.update(cx, |ed, cx| {
                                ed.set_highlighter(
                                    if enabled { "text" } else { language.token },
                                    cx,
                                );
                            });
                            cx.notify();
                        }
                    })),
            );
        }
        if *truncated {
            header = header.child(label("viewer.limit"));
            if let Some(file) = self.file.clone()
                && body.len() < source_limit(&file.path) - 4
            {
                header = header.child(
                    Button::new("text-load")
                        .small()
                        .label(label("viewer.document.load_text"))
                        .tooltip(format!(
                            "{} · {}",
                            label("viewer.document.load_text"),
                            self.rules
                                .size_units
                                .format(source_limit(&file.path) as u64)
                        ))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.read(
                                file.clone(),
                                None,
                                media::ReadMode::Text,
                                super::ReadAccess::Explicit,
                                cx,
                            )
                        })),
                );
            }
        }
        let Some(Ok(doc)) = document else {
            view = view.child(header);
            if let Some(Err(message)) = document {
                let reason = match message.as_str() {
                    "limit" => label("viewer.limit"),
                    "plugin_unavailable" => label("plugins.unavailable"),
                    "invalid" => label("viewer.media.invalid"),
                    _ => message.clone(),
                };
                view = view.child(
                    div()
                        .px_2()
                        .py_1()
                        .text_color(cx.theme().danger)
                        .child(reason),
                );
            }
            return view
                .child(div().flex_1().min_h_0().child(raw))
                .into_any_element();
        };
        header = header.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(doc.title.clone()),
        );
        let mut modes = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .px_2()
            .py_1()
            .flex_shrink_0()
            .bg(cx.theme().sidebar);
        for (mode, key) in [
            (Mode::Source, "viewer.document.raw"),
            (Mode::Formatted, "viewer.document.rich"),
            (Mode::Both, "viewer.document.both"),
        ] {
            modes = modes.child(
                Button::new(key)
                    .small()
                    .ghost()
                    .label(label(key))
                    .selected(!self.text.web.show_mapped_source && self.text.mode == mode)
                    .on_click(cx.listener(move |p, _, _, cx| p.set_mode(mode, cx))),
            );
        }
        if let Some(web) = &doc.web {
            let (modes, rendered) = self.text.web.render_web_preview(
                modes,
                web,
                self.file.as_ref().map(|file| file.path.as_path()),
                self.text.mode,
                win,
                cx,
            );
            let view = view.child(header).child(modes);
            return match rendered {
                Some(rendered) => {
                    self.render_formatted_preview(view, raw.into_any_element(), rendered, win, cx)
                }
                None => view
                    .child(div().flex_1().min_h_0().child(raw))
                    .into_any_element(),
            };
        }
        view = view.child(header).child(modes);
        if self.text.mode == Mode::Source {
            return view
                .child(div().flex_1().min_h_0().child(raw))
                .into_any_element();
        }
        let search = self
            .text
            .search
            .get_or_insert_with(|| {
                let field = cx.new(|cx| {
                    InputState::new(win, cx).placeholder(label("viewer.document.tree_filter"))
                });
                cx.subscribe(&field, |p, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        p.text.more = 0;
                        p.text.table.scroll.scroll_to_item(0, ScrollStrategy::Top);
                        p.text.scroll.set_offset(Point::default());
                        cx.notify();
                    }
                })
                .detach();
                field
            })
            .clone();
        let query = search.read(cx).value();
        let mut indices = if doc.table.is_some() {
            Vec::new()
        } else {
            doc.matching(&query, &self.text.collapsed)
        };
        let has_headings = doc
            .rows
            .iter()
            .any(|r| matches!(r.style, Style::Heading(_)));
        if self.text.show_outline {
            indices.retain(|i| matches!(doc.rows[*i].style, Style::Heading(_)));
        }
        // Render bounded pages even after jumping to the last heading.
        let page_size = grid::page_size(doc);
        let start = self
            .text
            .more
            .min(indices.len().saturating_sub(1) / page_size * page_size);
        let count = (start + page_size).min(indices.len());
        let mut tools = div()
            .flex()
            .gap_1()
            .items_center()
            .p_1()
            .flex_shrink_0()
            .child(
                div().min_w_0().flex_1().child(
                    Input::new(&search)
                        .id("tree-query")
                        .small()
                        .cleanable(true)
                        .aria_label(label("viewer.document.tree_filter")),
                ),
            );
        if has_headings {
            tools = tools.child(
                Button::new("doc-outline")
                    .small()
                    .label(label("viewer.document.outline"))
                    .selected(self.text.show_outline)
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.text.show_outline = !p.text.show_outline;
                        p.text.outline_changed = true;
                        p.text.more = 0;
                        p.text.scroll.set_offset(Point::default());
                        cx.notify();
                    })),
            );
        }
        if indices.len() > page_size {
            tools = tools
                .child(
                    Button::new("previous-blocks")
                        .xsmall()
                        .icon(IconName::ChevronLeft)
                        .accessibility_label(label("viewer.page_back"))
                        .disabled(start == 0)
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.text.more = start.saturating_sub(page_size);
                            p.text.scroll.set_offset(Point::default());
                            cx.notify();
                        })),
                )
                .child(format!(
                    "{}/{}",
                    start / page_size + 1,
                    indices.len().div_ceil(page_size)
                ))
                .child(
                    Button::new("next-blocks")
                        .xsmall()
                        .icon(IconName::ChevronRight)
                        .accessibility_label(label("viewer.page_next"))
                        .disabled(count == indices.len())
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.text.more = count;
                            p.text.scroll.set_offset(Point::default());
                            cx.notify();
                        })),
                );
        }
        let owner = cx.weak_entity();
        if doc.rows.iter().any(|r| r.children > 0) {
            let depth = doc.rows.iter().map(|r| r.depth).max().unwrap_or_default();
            tools = tools.child(
                Button::new("doc-depth")
                    .small()
                    .label(label("viewer.document.depth"))
                    .dropdown_menu(move |mut menu, _, _| {
                        for n in (1..=depth.min(12)).chain(std::iter::once(usize::MAX)) {
                            let owner = owner.clone();
                            let name = if n == usize::MAX {
                                label("viewer.document.expand")
                            } else {
                                format!("{} {n}", label("viewer.document.depth"))
                            };
                            menu = menu.item(PopupMenuItem::new(name).on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |p, cx| {
                                    if let Content::Ready {
                                        document: Some(Ok(d)),
                                        ..
                                    } = &p.content
                                    {
                                        p.text.collapsed = d
                                            .rows
                                            .iter()
                                            .enumerate()
                                            .filter_map(|(i, r)| {
                                                (r.depth >= n && r.children > 0).then_some(i)
                                            })
                                            .collect();
                                        cx.notify();
                                    }
                                });
                            }));
                        }
                        menu.scrollable(true)
                    }),
            );
        }
        let rows = if let Some(table) = &doc.table {
            self.text.table.render_table_preview(table, &query, cx)
        } else {
            let page = &indices[start..count];
            div()
                .id("doc-tree")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_scroll()
                .track_scroll(&self.text.scroll)
                .p_2()
                .children((0..page.len()).map(|pos| self.render_document_item(doc, page, pos, cx)))
                .when(!doc.grid_widths.is_empty(), |d| {
                    d.scrollbar(&self.text.scroll, ScrollbarAxis::Both)
                })
                .into_any_element()
        };
        let formatted = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .child(tools)
            .child(rows);
        self.render_formatted_preview(
            view,
            raw.into_any_element(),
            formatted.into_any_element(),
            win,
            cx,
        )
    }

    fn render_formatted_preview(
        &mut self,
        view: Div,
        raw: AnyElement,
        formatted: AnyElement,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = if self.text.mode == Mode::Both {
            let stacked = win.viewport_size().width < win.rem_size() * 85.;
            // Retain the dragged width and height independently even while the split
            // is unmounted in a single-view mode.
            let state = self.text.splits[usize::from(stacked)]
                .get_or_insert_with(|| cx.new(|_| ResizableState::default()));
            let split = if stacked {
                v_resizable("doc-pair-stacked")
            } else {
                h_resizable("doc-pair-columns")
            };
            split
                .with_state(state)
                .child(resizable_panel().child(raw))
                .child(resizable_panel().child(formatted))
                .into_any_element()
        } else {
            formatted.into_any_element()
        };
        view.child(div().flex_1().min_h_0().min_w_0().child(content))
            .into_any_element()
    }

    fn render_document_row(
        &self,
        i: usize,
        row: &Row,
        show_line_numbers: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let t = cx.theme();
        if self.text.show_outline
            && let Style::Heading(level) = row.style
        {
            return div()
                .id(("outline-heading", i))
                .flex()
                .items_center()
                .gap_2()
                .py_1()
                .pr_1()
                .rounded_sm()
                .when(self.text.selected_row == Some(i), |s| s.bg(t.accent))
                .map(|d| itinavis_ui_components::motion::hover_fill(d, Some(t.muted)))
                .cursor_pointer()
                .when(show_line_numbers, |s| {
                    s.child(
                        div()
                            .w(rems(3.5))
                            .text_right()
                            .text_xs()
                            .font_family("monospace")
                            .text_color(t.muted_foreground)
                            .child(row.line.to_string()),
                    )
                })
                .child(
                    div()
                        .pl(rems(f32::from(level.saturating_sub(1)) * 0.9))
                        .when(level == 1, |s| s.font_weight(FontWeight::SEMIBOLD))
                        .child(row.text.clone()),
                )
                .on_click(cx.listener(move |pane, _, _, cx| pane.jump(i, cx)))
                .into_any_element();
        }
        let folded = self.text.collapsed.contains(&i);
        let mut text = div().min_w_0().flex_1().child(row.text.clone());
        text = match row.style {
            Style::Heading(n) => text
                .text_size(rems((1.55 - 0.13 * n as f32).max(0.95)))
                .font_weight(FontWeight::BOLD)
                .text_color(t.primary)
                .pt_2()
                .pb_1(),
            Style::Quote => text
                .border_l_2()
                .border_color(t.primary)
                .pl_2()
                .text_color(t.muted_foreground),
            Style::Code | Style::Table => text
                .font_family("monospace")
                .bg(t.muted)
                .rounded_sm()
                .px_2()
                .py_1()
                .whitespace_nowrap(),
            Style::Paragraph => text.py_1(),
            _ => text.font_family("monospace").text_color(t.foreground),
        };
        let mut item = div()
            .id(("rich-row", i))
            .pl(rems(row.depth.min(12) as f32 * 0.8))
            .py_0p5()
            .flex()
            .gap_1()
            .items_start()
            .when(self.text.selected_row == Some(i), |d| d.bg(t.accent))
            .map(|d| itinavis_ui_components::motion::hover_fill(d, Some(t.muted)))
            .on_click(cx.listener(move |p, _, _, cx| p.jump(i, cx)));
        if row.children > 0 {
            item = item.child(
                Button::new(("fold", i))
                    .xsmall()
                    .ghost()
                    .accessibility_label(label(if folded {
                        "viewer.document.expand"
                    } else {
                        "viewer.document.collapse"
                    }))
                    .icon(if folded {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .on_click(cx.listener(move |p, _, _, cx| {
                        if !p.text.collapsed.remove(&i) {
                            p.text.collapsed.insert(i);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    })),
            );
        }
        if !row.title.is_empty() {
            item = item.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.primary)
                    .child(row.title.clone()),
            );
        }
        item = item.child(text);
        if !row.path.is_empty() {
            let path = row.path.clone();
            item = item.child(
                Button::new(("copy-path", i))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Copy)
                    .accessibility_label(label("viewer.document.copy_path"))
                    .tooltip(path.clone())
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                        cx.stop_propagation();
                    }),
            );
        }
        if row.links.is_empty() {
            return item.into_any_element();
        }
        div()
            .child(item)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .children(row.links.iter().enumerate().map(|(k, (name, url))| {
                        let url = url.clone();
                        Button::new(("web-link", i * 32 + k))
                            .small()
                            .ghost()
                            .label(format!("↗ {name}"))
                            .tooltip(url.clone())
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    })),
            )
            .into_any_element()
    }
}
