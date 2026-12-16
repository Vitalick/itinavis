use super::*;
use crate::appearance::{attribute_overlay, file_accent};

impl FilePane {
    pub(crate) fn entry_icon(&self, entry: &Entry, marked: bool, edge: f32, cx: &App) -> Div {
        let link = entry.metadata.symlink == Some(true);
        self.decorate_icon(&entry.path, entry.kind == Kind::Folder, link, edge, cx)
            .when(
                entry.hidden && self.options.selection.dim_hidden && !marked,
                |d| d.opacity(0.65),
            )
            .when(self.show_attribute(entry.hidden, entry.system), |d| {
                d.child(attribute_overlay(cx))
            })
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

    fn show_attribute(&self, hidden: bool, system: bool) -> bool {
        self.options.icons.mode != IconMode::Hidden
            && ((hidden && self.options.hidden_overlay)
                || (system && self.options.system_overlay()))
    }

    pub(crate) fn folder_glyph(&self, path: &Path, hidden: bool, system: bool, cx: &App) -> Div {
        self.decorate_icon(path, true, false, 1., cx)
            .when(hidden && self.options.selection.dim_hidden, |d| {
                d.opacity(0.65)
            })
            .when(self.show_attribute(hidden, system), |d| {
                d.child(attribute_overlay(cx))
            })
    }

    fn decorate_icon(&self, path: &Path, folder: bool, link: bool, edge: f32, cx: &App) -> Div {
        let options = self.options.icons;
        let size = options.size(edge);
        let frame = div().relative().flex_none();
        if options.mode == IconMode::Hidden {
            // Reserve a narrow slot so marking a row never shifts its name.
            return frame.size(rems(if edge > 1. { 1. } else { 0.68 }));
        }
        let frame = frame.size(rems(size));
        let frame = if options.mode == IconMode::Standard {
            frame.child(standard(folder, size, cx))
        } else if let Some(rule) = self.custom_icon(path, folder) {
            frame.child(rule.preview())
        } else {
            frame.child(self.path_icon(path, folder, size, link))
        };
        frame.when(
            options.shortcuts && (link || crate::icon_options::shortcut(path)),
            |d| {
                let badge = rems(if edge > 1. { 1. } else { 0.7 });
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .bg(cx.theme().background)
                        .text_color(file_accent(cx))
                        .size(badge)
                        .text_size(badge)
                        .line_height(badge)
                        .child("↗"),
                )
            },
        )
    }
}

fn standard(folder: bool, size: f32, cx: &App) -> Icon {
    Icon::new(if folder {
        IconName::Folder
    } else {
        IconName::File
    })
    .size(rems(size))
    .text_color(cx.theme().muted_foreground)
}

impl IconOptions {
    pub fn sample(self, folder: bool, edge: f32, cx: &App) -> Div {
        let size = self.size(edge);
        let frame = div().size(rems(size)).flex_none();
        match self.mode {
            IconMode::Hidden => frame,
            IconMode::Standard => frame.child(standard(folder, size, cx)),
            _ => frame.child(FileIcon::by_type(Path::new("sample.txt"), folder).sized(size)),
        }
    }
}
