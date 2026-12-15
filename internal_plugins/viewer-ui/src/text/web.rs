//! Load only adjacent source maps. Embedded source URLs never trigger requests.
use super::*;
use itinavis_viewer::document::{
    web::{Source, Web, sources},
    wire::web::MAX_MAP,
};
use std::ffi::{OsStr, OsString};

#[derive(Default)]
pub(super) struct State {
    editor: Option<Entity<EditorState>>,
    task: Option<Task<()>>,
    map: Map,
    loaded_name: Option<OsString>,
    selected: Option<usize>,
}

#[derive(Default)]
enum Map {
    #[default]
    Idle,
    Confirm(OsString),
    Ready(Arc<Vec<Source>>),
    Error(String),
}

fn sibling(path: &Path) -> Option<std::ffi::OsString> {
    let mut name = path.file_name()?.to_owned();
    name.push(".map");
    Some(name)
}

fn target(path: &Path, web: &Web) -> Option<OsString> {
    web.map_name
        .as_deref()
        .map(OsString::from)
        .or_else(|| sibling(path))
}

fn load(
    file: &Location,
    declared: Option<&str>,
    limit: usize,
    approved: Option<&OsStr>,
    active: &impl Fn() -> bool,
) -> io::Result<Map> {
    let parent = file.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    // The provider may encode names in paths (object storage in particular).
    let mut sibling = file.source.transfer_name(&file.path)?;
    sibling.push(".map");
    let named = declared.map(OsStr::new).filter(|name| *name != sibling);
    for name in named.into_iter().chain([sibling.as_os_str()]) {
        if !active() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let path = file.source.child(parent, name)?;
        let info = match file.source.transfer_info(&path) {
            Ok(Some(info)) if info.kind == itinavis_files::Kind::File => info,
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let limit = if approved == Some(name) {
            MAX_MAP
        } else {
            limit
        };
        let overflow = |size: u64| {
            if size > MAX_MAP as u64 {
                Some(Map::Error("limit".into()))
            } else if size > limit as u64 {
                Some(Map::Confirm(name.to_owned()))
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
        return Ok(match sources(source) {
            Ok(files) if !files.is_empty() => Map::Ready(Arc::new(files)),
            Ok(_) => Map::Error("missing".into()),
            Err(reason) => Map::Error(reason),
        });
    }
    Ok(Map::Idle)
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
        let Some(web) = &doc.web else { return };
        let state = &mut self.text.web;
        state.reconcile(&file.path, web);
        if state.task.is_some() || (!manual && state.loaded_name.is_some()) {
            return;
        }
        let Some(name) = target(&file.path, web) else {
            return;
        };
        let declared = web.map_name.clone();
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
        state.loaded_name = Some(name);
        let lifetime = Arc::new(());
        let request = Arc::downgrade(&lifetime);
        let task = cx.background_spawn(async move {
            let _slot = DECODERS.acquire().await;
            if request.strong_count() == 0 {
                return Map::Idle;
            }
            match load(
                &file,
                declared.as_deref(),
                limit,
                approved.as_deref(),
                &|| request.strong_count() > 0,
            ) {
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
                if manual && matches!(state.map, Map::Ready(_)) {
                    pane.select_source(Some(0), cx);
                }
                cx.notify();
            });
        }));
        if manual {
            cx.notify();
        }
    }

    fn select_source(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        self.text.web.selected = index;
        self.text.web.editor = None;
        if self.text.mode == Mode::Source {
            self.set_mode(Mode::Both, cx);
        }
        cx.notify();
    }
}

impl State {
    // Reading the rest of the same bundle can overlap map discovery. Keep
    // both pending lookups and misses until we know the final directive.
    pub(super) fn reload(&mut self) -> Self {
        self.editor = None;
        std::mem::take(self)
    }

    fn reconcile(&mut self, path: &Path, web: &Web) {
        // The end of the generated file can declare a different sibling.
        // Keep a selected embedded source only when it belongs to that map.
        if self.loaded_name.is_some() && self.loaded_name != target(path, web) {
            *self = Self::default();
        }
    }

    fn controls(&self, mut modes: Div, path: &Path, web: &Web, cx: &Context<PreviewPane>) -> Div {
        match &self.map {
            Map::Ready(files) => {
                let owner = cx.weak_entity();
                let files = files.clone();
                let selected = self.selected;
                let title = selected.and_then(|i| files.get(i)).map_or_else(
                    || format!(".map · {}", files.len()),
                    |f| display_name(&f.name),
                );
                let brief = if title.chars().count() > 38 {
                    let start = title.char_indices().rev().nth(35).map_or(0, |(i, _)| i);
                    format!("…{}", &title[start..])
                } else {
                    title.clone()
                };
                modes.child(
                    Button::new("web-sources")
                        .small()
                        .icon(IconName::ChevronDown)
                        .label(brief)
                        .tooltip(title)
                        .dropdown_menu(move |mut menu, _, _| {
                            let pick = |index| {
                                let owner = owner.clone();
                                let snapshot = Arc::downgrade(&files);
                                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                                    let _ = owner.update(cx, |pane, cx| {
                                        if let Map::Ready(current) = &pane.text.web.map
                                            && snapshot.ptr_eq(&Arc::downgrade(current))
                                        {
                                            pane.select_source(index, cx);
                                        }
                                    });
                                }
                            };
                            menu = menu.item(
                                PopupMenuItem::new(label("doc_rich"))
                                    .checked(selected.is_none())
                                    .on_click(pick(None)),
                            );
                            for (i, source) in files.iter().enumerate() {
                                menu = menu.item(
                                    PopupMenuItem::new(display_name(&source.name))
                                        .checked(selected == Some(i))
                                        .on_click(pick(Some(i))),
                                );
                            }
                            menu.scrollable(true)
                        }),
                )
            }
            status => {
                let Some(target) = target(path, web) else {
                    return modes;
                };
                let name = match status {
                    Map::Confirm(name) => name,
                    _ => &target,
                }
                .to_string_lossy();
                let title = match status {
                    Map::Confirm(_) => format!("{} · {name}", label("preview_media_load")),
                    _ if self.task.is_some() => label("loading"),
                    _ => ".map".into(),
                };
                if let Map::Error(reason) = status {
                    let reason = match reason.as_str() {
                        "missing" => format!("sourcesContent · {}", label("doc_no_matches")),
                        "limit" => format!("{} · 8 MiB", label("search_limited")),
                        "invalid" => label("preview_media_invalid"),
                        _ => format!("{} · {reason}", label("failed")),
                    };
                    modes =
                        modes.child(div().text_xs().text_color(cx.theme().danger).child(reason));
                }
                modes.child(
                    Button::new("web-map")
                        .small()
                        .disabled(self.task.is_some())
                        .label(title)
                        .tooltip(format!("{} · {name}", label("open")))
                        .on_click(cx.listener(move |pane, _, _, cx| pane.request_map(true, cx))),
                )
            }
        }
    }

    pub(super) fn render(
        &mut self,
        mut modes: Div,
        web: &Web,
        path: Option<&Path>,
        mode: Mode,
        win: &mut Window,
        cx: &mut Context<PreviewPane>,
    ) -> (Div, Option<AnyElement>) {
        if let Some(path) = path {
            modes = self.controls(modes, path, web, cx);
        }
        if mode == Mode::Source {
            return (modes, None);
        }
        if self.editor.is_none() {
            let (body, language) = match (&self.map, self.selected) {
                (Map::Ready(files), Some(i)) if i < files.len() => {
                    let source = &files[i];
                    let name = source.name.split(['?', '#']).next().unwrap_or_default();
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
                            "search_limited"
                        } else {
                            "preview_media_invalid"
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
                    .searchable(true)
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
