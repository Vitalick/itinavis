use super::*;
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

/// Which layer owns a local file drag. A standalone pane uses GPUI.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum FileDragMode {
    #[default]
    Gpui,
    Native,
    NativeWithFallback,
}

impl Global for FileDragMode {}

impl FileDragMode {
    fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }
}

/// The pointer must cross the drag threshold before we snapshot any entries.
/// A selection can be large, so never clone it for every rendered row.
#[derive(Default, Clone)]
pub struct FileDrag(OnceCell<Rc<DraggedFiles>>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileDropAction {
    Copy,
    Move,
    Link,
}

impl FileDropAction {
    pub fn from_window(win: &Window, cx: &App) -> Self {
        Self::requested(win.modifiers(), cx.platform_info().is_mac(), Self::Copy)
    }

    pub fn requested(keys: Modifiers, mac: bool, default: Self) -> Self {
        match (mac, keys.alt, keys.platform, keys.control, keys.shift) {
            (true, true, true, ..) | (false, true, ..) | (false, _, _, true, true) => Self::Link,
            (true, true, ..) | (false, _, _, true, _) => Self::Copy,
            (true, _, true, ..) | (_, _, _, _, true) => Self::Move,
            _ => default,
        }
    }
}

#[derive(Clone)]
pub struct DraggedFiles {
    /// Native loops can reset the window's modifiers before GPUI handles Submit.
    pub submitted: Cell<Option<FileDropAction>>,
    pub pane: WeakEntity<FilePane>,
    pub folder: Location,
    pub entries: Vec<Entry>,
    /// Keep a drop bound to the pane under the last pointer move. A tab
    /// closing under a stationary cursor must not redirect a file transfer.
    target: RefCell<Option<(EntityId, Location)>>,
}

pub enum DropSource {
    Pane(DraggedFiles),
    External(ExternalPaths),
}

pub struct FolderDrop {
    pub folder: Location,
    pub source: DropSource,
}

// GPUI dispatches a single native drag at a time. Remember the identity of
// the last hovered target, without keeping a disconnected mount alive.
pub struct ExternalHover {
    pane: EntityId,
    source: std::sync::Weak<dyn itinavis_files::FileSource>,
    path: PathBuf,
    action: Option<FileDropAction>,
}

impl Global for ExternalHover {}

impl ExternalHover {
    pub fn destination(cx: &App) -> Option<(EntityId, Location)> {
        let last = cx.try_global::<Self>()?;
        Some((
            last.pane,
            Location {
                source: last.source.upgrade()?,
                path: last.path.clone(),
            },
        ))
    }

    pub fn record(pane: EntityId, folder: &Location, cx: &mut App) {
        cx.set_global(Self {
            pane,
            source: Arc::downgrade(&folder.source),
            path: folder.path.clone(),
            // A plain GPUI ExternalPaths event has no source effect mask.
            action: Some(FileDropAction::Copy),
        });
    }

    pub fn action(cx: &App) -> Option<FileDropAction> {
        cx.try_global::<Self>()?.action
    }

    pub fn set_action(action: Option<FileDropAction>, cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.global_mut::<Self>().action = action;
        }
    }

    pub fn matches(pane: EntityId, folder: &Location, cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|last| {
            last.pane == pane
                && last.path == folder.path
                && last
                    .source
                    .upgrade()
                    .is_some_and(|s| Arc::ptr_eq(&s, &folder.source))
        })
    }
}

impl FilePane {
    pub(super) fn folder_drop<E: InteractiveElement>(
        &self,
        row: E,
        index: usize,
        cx: &Context<Self>,
    ) -> E {
        let expected = self.entries[index].path.clone();
        let path = expected.clone();
        let target = self.folder.at(expected.clone());
        let external = target.clone();
        let id = cx.entity_id();
        let tint = cx.theme().list_active;
        row.drag_over::<FileDrag>(move |s, drag, win, cx| {
            if drag
                .files()
                .is_some_and(|files| files.can_drop(FileDropAction::from_window(win, cx), cx))
            {
                s.bg(tint)
            } else {
                s
            }
        })
        .drag_over::<ExternalPaths>(move |s, _, _, cx| {
            if ExternalHover::action(cx).is_some() {
                s.bg(tint)
            } else {
                s
            }
        })
        .on_drag_move(move |event: &DragMoveEvent<FileDrag>, _, cx| {
            if event.bounds.contains(&event.event.position)
                && let Some(files) = event.drag(cx).files()
            {
                files.hover(id, &target);
            }
        })
        .on_drag_move(move |event: &DragMoveEvent<ExternalPaths>, _, cx| {
            if event.bounds.contains(&event.event.position) {
                ExternalHover::record(id, &external, cx);
            }
        })
        .on_drop(cx.listener(move |pane, drag: &FileDrag, win, cx| {
            if let Some(files) = drag.files() {
                // The pane event is delivered after this pointer callback.
                let files = files.clone();
                files
                    .submitted
                    .set(Some(FileDropAction::from_window(win, cx)));
                pane.drop_into(index, &path, DropSource::Pane(files), cx);
            }
        }))
        .on_drop(cx.listener(move |pane, paths: &ExternalPaths, _, cx| {
            pane.drop_into(index, &expected, DropSource::External(paths.clone()), cx);
        }))
    }

    fn drop_into(&self, index: usize, path: &Path, source: DropSource, cx: &mut Context<Self>) {
        if self.ready()
            && self.writable()
            && !self.nested_map_selection()
            && self
                .entries
                .get(index)
                .is_some_and(|e| e.kind == Kind::Folder && e.path == path)
        {
            cx.emit(PaneEvent::DropFiles(Box::new(FolderDrop {
                folder: self.folder.at(path.to_owned()),
                source,
            })));
        }
    }
}

impl DraggedFiles {
    pub fn can_drop(&self, action: FileDropAction, cx: &App) -> bool {
        let target = self.target.borrow();
        let Some((_, folder)) = target.as_ref() else {
            return false;
        };
        if folder.source.publication() == itinavis_files::Publication::ReadOnly {
            return false;
        }
        if self.folder.same_storage(folder) {
            let path = folder.storage_path();
            if self.folder.storage_path() == path
                || self.entries.iter().any(|e| {
                    e.kind == Kind::Folder
                        && path.starts_with(self.folder.source.storage_path(&e.path))
                })
            {
                return false;
            }
        }
        match action {
            FileDropAction::Copy => true,
            FileDropAction::Move => self.pane.upgrade().is_some_and(|p| p.read(cx).writable()),
            FileDropAction::Link => {
                self.has_native_paths(cx)
                    && (folder.source.as_ref() as &dyn std::any::Any)
                        .is::<itinavis_files::LocalFiles>()
            }
        }
    }

    pub fn hover(&self, id: EntityId, folder: &Location) {
        *self.target.borrow_mut() = Some((id, folder.clone()));
    }

    pub fn matches_target(&self, id: EntityId, folder: &Location) -> bool {
        self.target
            .borrow()
            .as_ref()
            .is_none_or(|(pane, previous)| {
                *pane == id
                    && Arc::ptr_eq(&previous.source, &folder.source)
                    && previous.path == folder.path
            })
    }
    fn has_native_paths(&self, cx: &App) -> bool {
        self.pane.upgrade().is_some_and(|owner| {
            let pane = owner.read(cx);
            pane.ready() && pane.folder.same_location(&self.folder)
        }) && (self.folder.source.as_ref() as &dyn std::any::Any).is::<itinavis_files::LocalFiles>()
            && self
                .entries
                .iter()
                .all(|e| e.path.is_absolute() && e.kind != Kind::Other)
    }

    /// Only paths in the native filesystem can be opened by another application.
    /// Resolve them from the drag snapshot, even if the marks have since changed.
    pub fn native_paths(&self, cx: &App) -> Option<FileDragPaths> {
        if !self.has_native_paths(cx) {
            return None;
        }
        Some(FileDragPaths::new(
            self.entries
                .iter()
                .map(|e| (e.path.clone(), e.kind == Kind::Folder)),
        ))
    }
}

impl FileDrag {
    pub fn files(&self) -> Option<&DraggedFiles> {
        self.0.get().map(Rc::as_ref)
    }

    pub(super) fn external_payload(&self, cx: &App) -> Option<ExternalDragPayload> {
        // The native session already owns the drag at the threshold. A
        // second handoff on window exit would duplicate the drag.
        if FileDragMode::current(cx) == FileDragMode::Native {
            return None;
        }
        self.files()?
            .native_paths(cx)
            .map(ExternalDragPayload::Files)
    }

    pub(super) fn start(
        &self,
        origin: &WeakEntity<FilePane>,
        index: usize,
        path: &Path,
        cx: &mut App,
    ) -> Entity<DragCaption> {
        let mut name = String::new();
        if let Some(owner) = origin.upgrade() {
            let pane = owner.read(cx);
            if let Some(row) = pane.entries.get(index)
                && row.path == path
                && row.kind != Kind::Other
                && pane.ready()
                && !pane.is_computer()
                && !pane.nested_map_selection()
            {
                let entries = if pane.marked.contains(path) {
                    pane.selected_items()
                } else {
                    vec![row.clone()]
                };
                if !entries.is_empty() {
                    let file = path.file_name().unwrap_or_default().to_string_lossy();
                    name = if entries.len() == 1 {
                        file.into_owned()
                    } else {
                        format!("{file} +{}", entries.len() - 1)
                    };
                    let files = Rc::new(DraggedFiles {
                        pane: origin.clone(),
                        folder: pane.folder.clone(),
                        entries,
                        target: RefCell::default(),
                        submitted: Cell::default(),
                    });
                    let _ = self.0.set(files.clone());
                    // Hand off at the drag threshold, while still over the
                    // source pane. One system image follows the whole gesture.
                    let mode = FileDragMode::current(cx);
                    if mode != FileDragMode::Gpui
                        && (files.folder.source.as_ref() as &dyn std::any::Any)
                            .is::<itinavis_files::LocalFiles>()
                    {
                        owner.update(cx, |_, cx| cx.emit(PaneEvent::DragLocalFiles(files)));
                        if mode == FileDragMode::Native {
                            return cx.new(|_| DragCaption(None, None));
                        }
                    }
                }
            }
        }
        cx.new(|_| DragCaption(Some(name), self.0.get().cloned()))
    }
}

pub(super) struct DragCaption(Option<String>, Option<Rc<DraggedFiles>>);

impl Render for DragCaption {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let action = FileDropAction::from_window(win, cx);
        let (icon, caption) = match action {
            _ if self
                .1
                .as_ref()
                .is_none_or(|files| !files.can_drop(action, cx)) =>
            {
                (IconName::Close, None)
            }
            FileDropAction::Copy => (IconName::Copy, Some("transfer.copy.title")),
            FileDropAction::Move => (IconName::ArrowRight, Some("common.move")),
            FileDropAction::Link => (IconName::Plus, Some("transfer.link")),
        };
        let Some(name) = &self.0 else {
            return Empty.into_any_element();
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .shadow_md()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .border_1()
            .border_color(cx.theme().list_active_border)
            .text_sm()
            .child(Icon::new(icon).small())
            .children(caption.map(label))
            .child(div().max_w(rems(22.)).truncate().child(name.clone()))
            .into_any_element()
    }
}
