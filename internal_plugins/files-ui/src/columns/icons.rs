use super::*;
use crate::appearance::{attribute_overlay, file_accent};

impl FilePane {
    pub(crate) fn entry_icon(&self, entry: &Entry, marked: bool, edge: f32, cx: &App) -> Div {
        let image = self.path_icon(&entry.path, entry.kind == Kind::Folder, edge);
        self.decorate_icon(image, entry.hidden, entry.system, marked, cx)
            .when(marked, |icon| {
                let badge = rems(if edge > 1. { 1. } else { 0.68 });
                icon.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .size(badge)
                        .rounded_full()
                        .bg(file_accent(cx))
                        .text_color(Hsla::white())
                        .child(Icon::new(assets::IconName::Check).size(badge)),
                )
            })
    }

    pub(crate) fn folder_glyph(&self, path: &Path, hidden: bool, system: bool, cx: &App) -> Div {
        self.decorate_icon(self.path_icon(path, true, 1.), hidden, system, false, cx)
    }

    fn decorate_icon(
        &self,
        image: FileIcon,
        hidden: bool,
        system: bool,
        marked: bool,
        cx: &App,
    ) -> Div {
        div()
            .relative()
            .flex_none()
            .child(image)
            .when(
                hidden && self.options.selection.dim_hidden && !marked,
                |d| d.opacity(0.65),
            )
            .when(self.options.hidden_overlay && (hidden || system), |d| {
                d.child(attribute_overlay(cx))
            })
    }
}
