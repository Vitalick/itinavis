//! An index supplies candidate names. The file pane still validates every
//! path component and reapplies the same scope and search criteria.
use super::*;
use itinavis_files::child_path;
use std::fs::File;
use std::path::Component;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::pin_property;
#[cfg(not(windows))]
mod unsupported;

#[derive(Clone)]
pub(super) struct Executable {
    path: PathBuf,
    #[cfg(windows)]
    fingerprint: [u8; 32],
}

trait SearchIndex: Sized {
    fn supports_root(path: &Path) -> bool;
    fn select(path: PathBuf) -> io::Result<Self>;
    fn run(&self, scope: &Scope, scan: &Scan) -> io::Result<String>;
    fn pin_folder(path: &Path) -> io::Result<Vec<File>>;
    fn pin(path: &Path) -> io::Result<(File, Entry)>;
}

#[derive(Default)]
pub(super) struct Selection {
    program: Option<Executable>,
    pub enabled: bool,
}

impl Selection {
    pub fn attach(&self, mut query: Query, root: &Location) -> Result<Query, &'static str> {
        if self.enabled {
            if !available(root) || !query.roots.is_empty() {
                return Err("search.index.scope");
            }
            query.index = Some(self.program.clone().ok_or("search.index.bad_program")?);
        }
        Ok(query)
    }
}

impl Search {
    fn choose_index(&mut self, cx: &mut Context<Self>) {
        if !self.location(cx).as_ref().is_some_and(available) {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("search.index.choose").into()),
        });
        cx.spawn(async move |owner, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_spawn(async move { Executable::select(path) })
                .await;
            let _ = owner.update(cx, |s, cx| {
                s.reset(cx);
                s.index = Selection::default();
                match result {
                    Ok(program) => s.index.program = Some(program),
                    Err(e) => s.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn index_form(&self, cx: &Context<Self>) -> Div {
        let path = self
            .index
            .program
            .as_ref()
            .map(|p| p.path.display().to_string());
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("search.index.choose")
                            .small()
                            .label(label("search.index.choose"))
                            .on_click(cx.listener(|s, _, _, cx| s.choose_index(cx))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(path.clone().unwrap_or_else(|| label("search.index.empty"))),
                    )
                    .child(
                        Button::new("search.index.enable")
                            .small()
                            .label(label("search.index.enable"))
                            .disabled(path.is_none())
                            .selected(self.index.enabled)
                            .toggled(self.index.enabled)
                            .on_click(cx.listener(|s, _, _, cx| {
                                if s.index.program.is_some() {
                                    s.index.enabled = !s.index.enabled;
                                    s.reset(cx);
                                }
                            })),
                    ),
            )
            .child(div().text_xs().child(label("search.index.hint")))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("search.index.limits")),
            )
    }
}

pub(super) fn available(root: &Location) -> bool {
    root.source.local_staging() && !root.source.is_remote() && Executable::supports_root(&root.path)
}

fn scope_error() -> io::Error {
    io::Error::other(label("search.index.scope"))
}

pub(super) struct Scope {
    path: PathBuf,
    _guards: Vec<File>,
}

impl Scope {
    pub fn new(root: &Location) -> io::Result<Self> {
        if !available(root) {
            return Err(scope_error());
        }
        Ok(Self {
            path: root.path.clone(),
            _guards: Executable::pin_folder(&root.path)?,
        })
    }

    pub fn run(&self, program: &Executable, scan: &Scan) -> io::Result<String> {
        program.run(self, scan)
    }

    pub fn candidate(
        &self,
        path: &Path,
        q: &Query,
        options: PaneOptions,
    ) -> io::Result<Option<(Entry, Vec<File>)>> {
        let Ok(relative) = path.strip_prefix(&self.path) else {
            return Ok(None);
        };
        let depth = relative.components().count();
        if depth == 0 || depth - 1 > q.depth || !q.index_candidate(relative) {
            return Ok(None);
        }
        let mut guards = Vec::new();
        let mut parent = self.path.clone();
        for (i, part) in relative.components().enumerate() {
            let Component::Normal(name) = part else {
                return Ok(None);
            };
            parent = child_path(&parent, name)?;
            if i == 0 && q.rules.selected && !q.selection.contains(&parent) {
                return Ok(None);
            }
            let (guard, item) = Executable::pin(&parent)?;
            guards.push(guard);
            if !q.visible(&item, options)
                || (item.kind == Kind::Folder
                    && !q.descend(parent.strip_prefix(&self.path).map_err(|_| scope_error())?))
            {
                return Ok(None);
            }
            if i + 1 == depth {
                return Ok(Some((item, guards)));
            }
            if item.kind != Kind::Folder {
                return Ok(None);
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::{Location, Query, Selection};
    use itinavis_files::LocalFiles;
    use std::sync::Arc;

    #[test]
    fn search_index_is_opt_in_and_never_implicitly_selects_a_program() {
        let folder = tempfile::tempdir().unwrap();
        let root = Location {
            source: Arc::new(LocalFiles),
            path: folder.path().to_owned(),
        };
        let query = || Query::new([""; 4], true, false).unwrap();
        let mut selection = Selection::default();
        assert!(selection.attach(query(), &root).unwrap().index.is_none());
        selection.enabled = true;
        assert!(selection.attach(query(), &root).is_err());
    }
}
