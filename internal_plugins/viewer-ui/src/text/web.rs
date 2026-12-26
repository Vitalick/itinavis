//! Load only adjacent source maps. Embedded source URLs never trigger requests.
use super::*;
use itinavis_viewer::document::{
    web::{Source, Web, mapped_source},
    wire::web::MAX_MAP,
};
use std::ffi::{OsStr, OsString};

#[derive(Default)]
pub(super) struct WebPreview {
    editor: Option<Entity<EditorState>>,
    task: Option<Task<()>>,
    map: Map,
    checked_source_map: bool,
    pub(super) show_mapped_source: bool,
    chose_mode: bool,
}

#[derive(Default)]
enum Map {
    #[default]
    Idle,
    Confirm(OsString),
    Ready {
        name: OsString,
        source: Source,
    },
    Error(String),
}

fn sibling(path: &Path) -> Option<std::ffi::OsString> {
    let mut name = path.file_name()?.to_owned();
    name.push(".map");
    Some(name)
}

fn load(
    file: &Location,
    limit: usize,
    approved: Option<&OsStr>,
    active: &impl Fn() -> bool,
) -> io::Result<Map> {
    let parent = file.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    // Let object storage decode the actual entry name. Only <asset>.map
    // is eligible, even if a bundle declares another sourceMappingURL.
    let asset = file.source.transfer_name(&file.path)?;
    let mut name = asset.clone();
    name.push(".map");
    if !active() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let path = file.source.child(parent, &name)?;
    let info = match file.source.transfer_info(&path) {
        Ok(Some(info)) if info.kind == itinavis_files::Kind::File => info,
        Ok(_) => return Ok(Map::Idle),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Map::Idle),
        Err(e) => return Err(e),
    };
    let limit = if approved == Some(&name) {
        MAX_MAP
    } else {
        limit
    };
    let overflow = |size: u64| {
        if size > MAX_MAP as u64 {
            Some(Map::Error("limit".into()))
        } else if size > limit as u64 {
            Some(Map::Confirm(name.clone()))
        } else {
            None
        }
    };
    if let Some(result) = info.size.and_then(overflow) {
        return Ok(result);
    }
    if !active() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut input = file.source.preview(&path, (limit + 1) as u64)?;
    let mut bytes = Vec::new();
    media::extend(&mut input, &mut bytes, limit + 1, active)?;
    if let Some(result) = overflow(bytes.len() as u64) {
        return Ok(result);
    }
    if !active() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let source = str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    Ok(
        match mapped_source(asset.to_str().ok_or(io::ErrorKind::InvalidData)?, source) {
            Ok(source) => Map::Ready { name, source },
            Err(reason) => Map::Error(reason),
        },
    )
}

fn display_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).collect()
}

impl PreviewPane {
    pub(crate) fn autoload_map(&mut self, cx: &mut Context<Self>) {
        self.request_map(false, cx);
    }

    fn request_map(&mut self, manual: bool, cx: &mut Context<Self>) {
        let (
            Some(file),
            Content::Ready {
                document: Some(Ok(doc)),
                ..
            },
        ) = (self.file.clone(), &self.content)
        else {
            return;
        };
        if doc.web.is_none() {
            return;
        }
        let state = &mut self.text.web;
        if state.task.is_some() || (!manual && state.checked_source_map) {
            return;
        }
        let limit = if file.source.is_remote() {
            media::Policy::new(None, self.rules.download_mib)
                .threshold
                .min(MAX_MAP)
        } else {
            MAX_MAP
        };
        let approved = match &state.map {
            Map::Confirm(name) if manual => Some(name.clone()),
            _ => None,
        };
        state.checked_source_map = true;
        if manual {
            state.chose_mode = false;
        }
        let lifetime = Arc::new(());
        let request = Arc::downgrade(&lifetime);
        let task = cx.background_spawn(async move {
            let _slot = DECODERS.acquire().await;
            if request.strong_count() == 0 {
                return Map::Idle;
            }
            match load(&file, limit, approved.as_deref(), &|| {
                request.strong_count() > 0
            }) {
                Ok(Map::Idle) if manual => {
                    Map::Error(io::Error::from(io::ErrorKind::NotFound).to_string())
                }
                Ok(map) => map,
                Err(e) if manual => Map::Error(e.to_string()),
                Err(_) => Map::Idle,
            }
        });
        state.map = Map::Idle;
        state.task = Some(cx.spawn(async move |owner, cx| {
            let map = task.await;
            drop(lifetime);
            let _ = owner.update(cx, |pane, cx| {
                let state = &mut pane.text.web;
                state.task = None;
                state.map = map;
                if matches!(state.map, Map::Ready { .. }) && !state.chose_mode {
                    state.set_mapped_source_visible(true);
                    if manual {
                        pane.remember_mode(None, cx);
                    }
                }
                cx.notify();
            });
        }));
        if manual {
            cx.notify();
        }
    }
}

impl WebPreview {
    fn set_mapped_source_visible(&mut self, show_mapped_source: bool) {
        if self.show_mapped_source != show_mapped_source {
            self.editor = None;
            self.show_mapped_source = show_mapped_source;
        }
    }

    pub(super) fn search_editor(
        &self,
        mode: Mode,
        win: &Window,
        cx: &App,
    ) -> Option<&Entity<EditorState>> {
        self.editor.as_ref().filter(|editor| match mode {
            Mode::Source => self.show_mapped_source,
            Mode::Formatted => true,
            Mode::Both => editor.focus_handle(cx).is_focused(win),
        })
    }

    /// Explicit mode changes take precedence over a late remote reply.
    pub(super) fn select_generated_source(&mut self) -> bool {
        self.chose_mode = true;
        let changed = self.show_mapped_source;
        self.set_mapped_source_visible(false);
        changed
    }

    // Reading the rest of the same bundle can overlap map discovery. Keep
    // pending lookups, misses and the user's choice of view for this file.
    pub(super) fn reload(&mut self) -> Self {
        // Extending the generated asset does not change the mapped text.
        // Preserve the user's selection, search and scroll position there.
        if !self.show_mapped_source {
            self.editor = None;
        }
        std::mem::take(self)
    }

    fn controls(&self, mut modes: Div, path: &Path, cx: &Context<PreviewPane>) -> Div {
        match &self.map {
            Map::Ready { name, source } => {
                let name = display_name(&name.to_string_lossy());
                let brief = if name.chars().count() > 38 {
                    let start = name.char_indices().rev().nth(35).map_or(0, |(i, _)| i);
                    format!("…{}", &name[start..])
                } else {
                    name.clone()
                };
                modes.child(
                    Button::new("web-source")
                        .small()
                        .ghost()
                        .selected(self.show_mapped_source)
                        .label(brief)
                        .tooltip(format!("{name} · {}", display_name(&source.name)))
                        .on_click(cx.listener(|pane, _, _, cx| {
                            pane.dismiss_find(cx);
                            pane.text.web.set_mapped_source_visible(true);
                            pane.remember_mode(None, cx);
                            cx.notify();
                        })),
                )
            }
            status => {
                let Some(target) = sibling(path) else {
                    return modes;
                };
                let name = match status {
                    Map::Confirm(name) => name,
                    _ => &target,
                }
                .to_string_lossy();
                let title = match status {
                    Map::Confirm(_) => format!("{} · {name}", label("viewer.media.load")),
                    _ if self.task.is_some() => label("status.loading"),
                    _ => ".map".into(),
                };
                if let Map::Error(reason) = status {
                    let reason = match reason.as_str() {
                        "missing" => {
                            format!("sourcesContent · {}", label("editor.search.no_matches"))
                        }
                        "limit" => format!("{} · 8 MiB", label("search.progress.limited")),
                        "invalid" => label("viewer.media.invalid"),
                        _ => format!("{} · {reason}", label("status.failed")),
                    };
                    modes =
                        modes.child(div().text_xs().text_color(cx.theme().danger).child(reason));
                }
                modes.child(
                    Button::new("web-map")
                        .small()
                        .disabled(self.task.is_some())
                        .label(title)
                        .tooltip(format!("{} · {name}", label("common.open")))
                        .on_click(cx.listener(move |pane, _, _, cx| pane.request_map(true, cx))),
                )
            }
        }
    }

    pub(super) fn render_web_preview(
        &mut self,
        mut modes: Div,
        web: &Web,
        path: Option<&Path>,
        mode: Mode,
        win: &mut Window,
        cx: &mut Context<PreviewPane>,
    ) -> (Div, Option<AnyElement>) {
        if let Some(path) = path {
            modes = self.controls(modes, path, cx);
        }
        if mode == Mode::Source && !self.show_mapped_source {
            return (modes, None);
        }
        if self.editor.is_none() {
            let (body, language) = match (&self.map, self.show_mapped_source) {
                (Map::Ready { source, .. }, true) => {
                    let name = source.file_name();
                    (
                        source.text.as_str(),
                        syntax::detect(Path::new(name), &source.text),
                    )
                }
                _ => match &web.formatted {
                    Ok(body) => (
                        body.as_str(),
                        Some(syntax::Language {
                            token: web.language,
                        }),
                    ),
                    Err(reason) if reason == "incomplete" => return (modes, None),
                    Err(reason) => {
                        let hint = if reason == "limit" {
                            "search.progress.limited"
                        } else {
                            "viewer.media.invalid"
                        };
                        return (
                            modes.child(div().text_color(cx.theme().danger).child(label(hint))),
                            None,
                        );
                    }
                },
            };
            self.editor = Some(cx.new(|cx| {
                let mut editor = EditorState::new(win, cx)
                    .line_number(true)
                    .searchable(false)
                    .soft_wrap(true)
                    .default_value(body.to_owned());
                if let Some(language) = language {
                    language.enable(&Format::Text, body, &mut editor, cx);
                }
                editor
            }));
        }
        let rendered = self.editor.as_ref().map(|editor| {
            div()
                .id("web-formatted")
                .size_full()
                .child(Editor::new(editor).h(relative(1.)).readonly(true).small())
                .into_any_element()
        });
        (modes, rendered)
    }
}

#[cfg(test)]
mod tests;
