//! Web previews never resolve source URLs. A user action requests only the
//! neighboring map, through the same file source and download policy.
use super::*;
use itinavis_viewer::document::{
    web::{Source, Web, sources},
    wire::web::MAX_MAP,
};
use std::io::Read;

#[derive(Default)]
pub(super) struct State {
    editor: Option<Entity<EditorState>>,
    task: Option<Task<()>>,
    map: Map,
    selected: Option<usize>,
}

#[derive(Default)]
enum Map {
    #[default]
    Idle,
    Confirm,
    Ready(Arc<Vec<Source>>),
    Error(String),
}

fn sibling(path: &Path) -> Option<std::ffi::OsString> {
    let mut name = path.file_name()?.to_owned();
    name.push(".map");
    Some(name)
}

fn load(file: Location, limit: usize) -> io::Result<Map> {
    let parent = file.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = sibling(&file.path).ok_or(io::ErrorKind::InvalidInput)?;
    let path = file.source.child(parent, &name)?;
    // Local file previews may otherwise follow a symlink outside this folder.
    if file.source.local_staging() {
        let metadata = std::fs::symlink_metadata(&path)?;
        if !metadata.is_file() || metadata.is_symlink() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    let budget = (limit + 1) as u64;
    let mut bytes = Vec::new();
    file.source
        .preview(&path, budget)?
        .take(budget)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Ok(if limit < MAX_MAP {
            Map::Confirm
        } else {
            Map::Error("limit".into())
        });
    }
    let source = str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    Ok(match sources(source) {
        Ok(files) if !files.is_empty() => Map::Ready(Arc::new(files)),
        Ok(_) => Map::Error("missing".into()),
        Err(reason) => Map::Error(reason),
    })
}

fn display_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).collect()
}

impl PreviewPane {
    fn request_map(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else {
            return;
        };
        let state = &mut self.text.web;
        if state.task.is_some() {
            return;
        }
        let limit = if file.source.is_remote() && !matches!(state.map, Map::Confirm) {
            media::Policy::new(None, self.rules.download_mib)
                .threshold
                .min(MAX_MAP)
        } else {
            MAX_MAP
        };
        let task = cx.background_spawn(async move {
            let _slot = DECODERS.acquire().await;
            load(file, limit).unwrap_or_else(|e| Map::Error(e.to_string()))
        });
        state.map = Map::Idle;
        state.task = Some(cx.spawn(async move |owner, cx| {
            let map = task.await;
            let _ = owner.update(cx, |pane, cx| {
                let state = &mut pane.text.web;
                state.task = None;
                state.map = map;
                if matches!(state.map, Map::Ready(_)) {
                    pane.select_source(Some(0), cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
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
    fn controls(&self, mut modes: Div, path: &Path, cx: &Context<PreviewPane>) -> Div {
        match &self.map {
            Map::Ready(files) => {
                let owner = cx.weak_entity();
                let files = files.clone();
                let selected = self.selected;
                let title = selected
                    .and_then(|i| files.get(i))
                    .map_or_else(|| ".map".into(), |f| display_name(&f.name));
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
                            let original = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label("doc_rich"))
                                    .checked(selected.is_none())
                                    .on_click(move |_, _, cx| {
                                        let _ = original
                                            .update(cx, |pane, cx| pane.select_source(None, cx));
                                    }),
                            );
                            for (i, source) in files.iter().enumerate() {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(display_name(&source.name))
                                        .checked(selected == Some(i))
                                        .on_click(move |_, _, cx| {
                                            let _ = owner.update(cx, |pane, cx| {
                                                pane.select_source(Some(i), cx)
                                            });
                                        }),
                                );
                            }
                            menu.scrollable(true)
                        }),
                )
            }
            status => {
                let Some(name) = sibling(path) else {
                    return modes;
                };
                let name = name.to_string_lossy();
                let title = match status {
                    Map::Confirm => format!("{} · {name}", label("preview_media_load")),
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
                        .on_click(cx.listener(|pane, _, _, cx| pane.request_map(cx))),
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
            modes = self.controls(modes, path, cx);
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
mod tests {
    use super::{Path, sibling};
    #[test]
    fn only_a_fixed_sibling_can_be_requested() {
        assert_eq!(sibling(Path::new("/x/main.js")).unwrap(), "main.js.map");
        assert_eq!(
            sibling(Path::new("/x/сайт.min.css")).unwrap(),
            "сайт.min.css.map"
        );
    }
}
