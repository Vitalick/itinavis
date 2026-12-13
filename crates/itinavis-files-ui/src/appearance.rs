//! File list settings shared by the active listing, tree, columns and settings samples.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneOptions {
    pub navigation: Option<Navigation>,
    pub compact: bool,
    pub show_hidden: bool,
    pub show_system: bool,
    pub exact_bytes: bool,
    pub brackets: bool,
    pub parent_at_root: bool,
    pub left_to_root: bool,
    pub drive_bar: bool,
    pub drive_selector: bool,
    pub always_root: bool,
    pub show_path: bool,
    pub breadcrumbs: bool,
    pub column_header: bool,
    pub status_bar: bool,
    pub hidden_overlay: bool,
    pub trailing_separator: bool,
    pub show_dots: bool,
    pub selection: SelectionStyle,
}

impl Default for PaneOptions {
    fn default() -> Self {
        Self {
            navigation: None,
            compact: false,
            show_hidden: false,
            show_system: false,
            exact_bytes: false,
            brackets: false,
            parent_at_root: false,
            left_to_root: false,
            drive_bar: true,
            drive_selector: true,
            always_root: false,
            show_path: true,
            breadcrumbs: true,
            column_header: true,
            status_bar: true,
            hidden_overlay: true,
            trailing_separator: false,
            show_dots: true,
            selection: SelectionStyle::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectionStyle {
    pub dim_hidden: bool,
    pub cursor: RowStyle,
    pub marked: RowStyle,
    pub both: RowStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowStyle {
    pub mono: bool,
    pub weight: Weight,
    pub ink: Ink,
    pub fill: Fill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Weight {
    Normal,
    Semibold,
    Bold,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ink {
    Text,
    Link,
    Muted,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fill {
    Plain,
    Subtle,
    Highlight,
}

impl Default for SelectionStyle {
    fn default() -> Self {
        let cursor = RowStyle {
            mono: false,
            weight: Weight::Semibold,
            ink: Ink::Text,
            fill: Fill::Highlight,
        };
        let marked = RowStyle {
            mono: false,
            weight: Weight::Bold,
            ink: Ink::Link,
            fill: Fill::Plain,
        };
        Self {
            dim_hidden: true,
            cursor,
            marked,
            both: RowStyle {
                fill: Fill::Highlight,
                ..marked
            },
        }
    }
}

impl PaneOptions {
    pub(super) fn for_source(mut self, remote: bool) -> Self {
        // Unix and SFTP already classify dot names as hidden. Only local Windows
        // listings have a separate switch for ordinary names beginning with a dot.
        self.show_dots |= remote || !cfg!(windows);
        self
    }
}

impl FilePane {
    pub(super) fn entry_name(&self, path: &Path, folder: bool) -> SharedString {
        let options = self.options;
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        if folder && path.file_name().is_some() && (options.brackets || options.trailing_separator)
        {
            let sep = if !options.trailing_separator {
                ""
            } else if self.folder.source.is_remote() {
                "/"
            } else {
                std::path::MAIN_SEPARATOR_STR
            };
            if options.brackets {
                format!("[{name}]{sep}").into()
            } else {
                format!("{name}{sep}").into()
            }
        } else {
            name.into()
        }
    }
}

impl SelectionStyle {
    fn role(self, selected: bool, marked: bool) -> Option<RowStyle> {
        match (selected, marked) {
            (true, true) => Some(self.both),
            (true, false) => Some(self.cursor),
            (false, true) => Some(self.marked),
            _ => None,
        }
    }

    /// Keep a constant border and icon slot when the cursor moves.
    pub fn row<T: Styled>(self, row: T, selected: bool, marked: bool, active: bool, cx: &App) -> T {
        let theme = cx.theme();
        let border = if selected && active {
            theme.list_active_border
        } else if selected {
            theme.muted_foreground
        } else {
            Hsla::transparent_black()
        };
        let row = row.border_1().border_color(border);
        let Some(style) = self.role(selected, marked) else {
            return row;
        };
        let bg = match style.fill {
            Fill::Plain => theme.background,
            Fill::Subtle => theme.muted,
            Fill::Highlight => theme.list_active,
        };
        let bg = if active {
            bg
        } else {
            theme.background.blend(bg.opacity(0.55))
        };
        row.bg(bg)
    }

    /// Apply a role only to the filename, never to the size or disclosure controls.
    pub fn name(
        self,
        text: SharedString,
        selected: bool,
        marked: bool,
        hidden: bool,
        cx: &App,
    ) -> Div {
        let theme = cx.theme();
        let name = div().flex_1().min_w_0().truncate().child(text);
        let Some(style) = self.role(selected, marked) else {
            return name.when(hidden && self.dim_hidden, |d| {
                d.text_color(theme.muted_foreground)
            });
        };
        let ink = match style.ink {
            Ink::Text => theme.foreground,
            Ink::Link => theme.link,
            Ink::Muted => theme.muted_foreground,
        };
        name.font_weight(match style.weight {
            Weight::Normal => FontWeight::NORMAL,
            Weight::Semibold => FontWeight::SEMIBOLD,
            Weight::Bold => FontWeight::BOLD,
        })
        .when(style.mono, |d| {
            d.font_family(theme.mono_font_family.clone())
        })
        .text_color(ink)
    }
}

impl PaneOptions {
    pub(super) fn icon(
        self,
        folder: bool,
        hidden: bool,
        system: bool,
        marked: bool,
        cx: &App,
    ) -> Div {
        let theme = cx.theme();
        let color = if hidden && self.selection.dim_hidden {
            theme.muted_foreground
        } else if folder || marked {
            theme.link
        } else {
            theme.foreground
        };
        let icon = if marked {
            IconName::Check
        } else if folder {
            IconName::Folder
        } else {
            IconName::File
        };
        div()
            .relative()
            .flex_shrink_0()
            .child(Icon::new(icon).small().text_color(color))
            .when(self.hidden_overlay && (hidden || system), |d| {
                d.child(
                    div()
                        .id("attribute-overlay")
                        .test_support()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .size_1()
                        .rounded_full()
                        .bg(theme.muted_foreground),
                )
            })
    }
}
