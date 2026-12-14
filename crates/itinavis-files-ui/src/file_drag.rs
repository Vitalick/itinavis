use super::*;
use std::cell::{OnceCell, RefCell};

/// The pointer must cross the drag threshold before we snapshot any entries.
/// A selection can be large, so never clone it for every rendered row.
#[derive(Default)]
pub struct FileDrag(OnceCell<DraggedFiles>);

pub struct DraggedFiles {
    pub pane: WeakEntity<FilePane>,
    pub folder: Location,
    pub entries: Vec<Entry>,
    /// Keep a drop bound to the pane under the last pointer move. A tab
    /// closing under a stationary cursor must not redirect a file transfer.
    target: RefCell<Option<(EntityId, Location)>>,
}

impl DraggedFiles {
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
}
impl FileDrag {
    pub fn files(&self) -> Option<&DraggedFiles> {
        self.0.get()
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
                    let _ = self.0.set(DraggedFiles {
                        pane: origin.clone(),
                        folder: pane.folder.clone(),
                        entries,
                        target: RefCell::default(),
                    });
                }
            }
        }
        cx.new(|_| DragCaption(name))
    }
}

pub(super) struct DragCaption(String);

impl Render for DragCaption {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(Icon::new(IconName::Copy).small())
            .child(div().max_w(rems(22.)).truncate().child(self.0.clone()))
    }
}
