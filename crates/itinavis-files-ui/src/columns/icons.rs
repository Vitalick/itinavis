use super::*;
use crate::appearance::{attribute_overlay, file_accent, folder_icon};
use gpui_kit::assets::IconName as Glyph;

// Inspect the suffix only. Listing an unfamiliar or remote file must not
// open it, touch the shell or wait for thumbnail generation.
fn document(path: &Path) -> Glyph {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return Glyph::File;
    };
    match ext.to_ascii_lowercase().as_str() {
        "7z" | "zip" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" => Glyph::FileArchive,
        "gif" | "png" | "jpg" | "jpeg" | "webp" | "heic" | "tiff" | "bmp" | "svg" | "avif" => {
            Glyph::FileImage
        }
        "flac" | "wav" | "ogg" | "mp3" | "m4a" | "aac" => Glyph::FileMusic,
        "mp4" | "webm" | "mov" | "mkv" | "avi" | "wmv" => Glyph::FileVideoCamera,
        "xls" | "xlsx" | "ods" | "csv" | "tsv" => Glyph::FileSpreadsheet,
        "md" | "txt" | "pdf" | "doc" | "docx" | "rtf" | "odt" | "log" => Glyph::FileText,
        "c" | "cpp" | "h" | "rs" | "py" | "go" | "js" | "ts" | "html" | "css" | "java" | "cs" => {
            Glyph::FileCode
        }
        "json" | "xml" | "yaml" | "yml" | "toml" => Glyph::FileBraces,
        "sh" | "bash" | "ps1" | "bat" | "cmd" => Glyph::FileTerminal,
        "lnk" | "url" | "desktop" => Glyph::FileSymlink,
        "ini" | "conf" | "cfg" => Glyph::FileCog,
        "key" | "pem" | "pub" | "pfx" => Glyph::FileKey,
        _ => Glyph::File,
    }
}

impl FilePane {
    pub(super) fn tile_icon(
        &self,
        entry: &Entry,
        selected: bool,
        marked: bool,
        edge: f32,
        cx: &App,
    ) -> Div {
        let icon = if entry.kind == Kind::Folder {
            appearance::scaled_folder_icon(self.design(), edge, cx)
        } else {
            let glyph = document(&entry.path);
            let color = self.ink(selected, marked, cx).unwrap_or_else(|| {
                if matches!(glyph, Glyph::File | Glyph::FileText | Glyph::FileCog) {
                    cx.theme().muted_foreground
                } else {
                    file_accent(cx)
                }
            });
            div()
                .size(rems(edge))
                .child(Icon::new(glyph).size(rems(edge)).text_color(color))
        };
        self.decorate_icon(icon, entry.hidden, entry.system, marked, cx)
            .when(marked, |icon| {
                icon.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .rounded_full()
                        .bg(file_accent(cx))
                        .text_color(Hsla::white())
                        .child(Icon::new(Glyph::Check).small()),
                )
            })
    }

    pub(crate) fn folder_glyph(&self, hidden: bool, system: bool, cx: &App) -> Div {
        if self.design() == FileDesign::Classic {
            return self.options.icon(true, hidden, system, false, cx);
        }
        self.decorate_icon(folder_icon(self.design(), cx), hidden, system, false, cx)
    }

    fn decorate_icon(&self, image: Div, hidden: bool, system: bool, marked: bool, cx: &App) -> Div {
        image
            .relative()
            .flex_none()
            .when(
                hidden && self.options.selection.dim_hidden && !marked,
                |d| d.opacity(0.65),
            )
            .when(self.options.hidden_overlay && (hidden || system), |d| {
                d.child(attribute_overlay(cx))
            })
    }

    pub(crate) fn entry_icon(&self, entry: &Entry, selected: bool, marked: bool, cx: &App) -> Div {
        let folder = entry.kind == Kind::Folder;
        if self.design() == FileDesign::Classic {
            return self
                .options
                .icon(folder, entry.hidden, entry.system, marked, cx);
        }
        if folder && !marked {
            return self.folder_glyph(entry.hidden, entry.system, cx);
        }
        let glyph = if marked {
            Glyph::Check
        } else {
            document(&entry.path)
        };
        let tint = self
            .ink(selected, marked, cx)
            .unwrap_or_else(|| match glyph {
                Glyph::File | Glyph::FileText | Glyph::FileCog => cx.theme().muted_foreground,
                _ => file_accent(cx),
            });
        let image = div()
            .size_4()
            .child(Icon::new(glyph).size_4().text_color(tint));
        self.decorate_icon(image, entry.hidden, entry.system, marked, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Glyph, Path, document};
    #[test]
    fn document_icons_follow_extensions_independently_of_case() {
        for (name, glyph) in [
            ("Фото.JpG", Glyph::FileImage),
            ("build.tar.gz", Glyph::FileArchive),
            ("book.XLSX", Glyph::FileSpreadsheet),
            (".profile", Glyph::File),
            ("image.png.unknown", Glyph::File),
        ] {
            assert_eq!(document(Path::new(name)), glyph);
        }
    }
}
