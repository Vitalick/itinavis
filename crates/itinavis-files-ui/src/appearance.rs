//! File list settings shared by the active listing, tree, columns and settings samples.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriveLabels {
    Letter,
    #[default]
    LetterName,
    IconName,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FolderSpace {
    #[default]
    MarkAndMeasure,
    Mark,
    Measure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusFields {
    pub name: bool,
    pub counts: bool,
    pub total: bool,
    pub size: bool,
    pub metadata: bool,
    pub hints: bool,
}

impl Default for StatusFields {
    fn default() -> Self {
        Self {
            name: true,
            counts: true,
            total: false,
            size: true,
            metadata: false,
            hints: true,
        }
    }
}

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
    pub drive_labels: DriveLabels,
    pub folder_space: FolderSpace,
    pub right_button_marks: bool,
    pub auto_measure_remote: bool,
    pub drive_selector: bool,
    pub always_root: bool,
    pub show_path: bool,
    pub breadcrumbs: bool,
    pub column_header: bool,
    pub status_bar: bool,
    pub status_fields: StatusFields,
    pub hidden_overlay: bool,
    pub trailing_separator: bool,
    pub show_dots: bool,
    #[serde(deserialize_with = "read_selection")]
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
            drive_labels: DriveLabels::default(),
            folder_space: FolderSpace::default(),
            right_button_marks: false,
            auto_measure_remote: false,
            drive_selector: true,
            always_root: false,
            show_path: true,
            breadcrumbs: true,
            column_header: true,
            status_bar: true,
            status_fields: StatusFields::default(),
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
            weight: Weight::Normal,
            ink: Ink::Text,
            fill: Fill::Subtle,
        };
        let marked = RowStyle {
            mono: false,
            weight: Weight::Normal,
            ink: Ink::Link,
            fill: Fill::Highlight,
        };
        Self {
            dim_hidden: true,
            cursor,
            marked,
            both: marked,
        }
    }
}

/// Older settings always serialized all three styles, even if the user
/// never opened the preferences. Only upgrade that exact stock combination.
fn read_selection<'de, D: serde::Deserializer<'de>>(input: D) -> Result<SelectionStyle, D::Error> {
    let style = SelectionStyle::deserialize(input)?;
    let old_mark = RowStyle {
        mono: false,
        weight: Weight::Bold,
        ink: Ink::Link,
        fill: Fill::Plain,
    };
    let old_cursor = RowStyle {
        mono: false,
        weight: Weight::Semibold,
        ink: Ink::Text,
        fill: Fill::Highlight,
    };
    let old_both = RowStyle {
        fill: Fill::Highlight,
        ..old_mark
    };
    Ok(
        if (style.cursor, style.marked, style.both) == (old_cursor, old_mark, old_both) {
            SelectionStyle {
                dim_hidden: style.dim_hidden,
                ..Default::default()
            }
        } else {
            style
        },
    )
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
            theme.primary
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
            Fill::Highlight if marked => {
                theme
                    .background
                    .blend(
                        theme
                            .primary
                            .opacity(if theme.is_dark() { 0.28 } else { 0.17 }),
                    )
            }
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
        // Only a clipped filename needs a tooltip. Use the actual remaining
        // width after the icon, padding and any badges have taken their space.
        let name = div().flex_1().min_w_0().h_full().child(container_query(
            move |size: Size<Pixels>, window, _| {
                let style = window.text_style();
                let font_size = style.font_size.to_pixels(window.rem_size());
                let run = style.to_run(text.len());
                let clipped = window
                    .text_system()
                    .shape_line(text.clone(), font_size, &[run], None)
                    .width
                    > size.width;
                div()
                    .flex()
                    .size_full()
                    .items_center()
                    .min_w_0()
                    .child(div().w_full().truncate().child(text.clone()))
                    .id("filename")
                    .when(clipped, |d| {
                        d.tooltip(move |win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(win, cx)
                        })
                    })
            },
        ));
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
