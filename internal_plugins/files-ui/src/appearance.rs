//! File list settings shared by the active listing, tree, columns and settings samples.
use super::*;
pub(crate) mod listing;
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
    pub design: FileDesign,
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
    pub system_context_menu: bool,
    pub auto_measure_remote: bool,
    pub drive_selector: bool,
    pub always_root: bool,
    pub show_path: bool,
    pub breadcrumbs: bool,
    pub column_header: bool,
    pub status_bar: bool,
    pub status_fields: StatusFields,
    pub hidden_overlay: bool,
    pub icons: IconOptions,
    pub trailing_separator: bool,
    pub show_dots: bool,
    #[serde(deserialize_with = "read_selection")]
    pub selection: SelectionStyle,
}

impl Default for PaneOptions {
    fn default() -> Self {
        Self {
            design: FileDesign::Classic,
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
            system_context_menu: FilePane::DEFAULT_SYSTEM_MENU,
            auto_measure_remote: false,
            drive_selector: true,
            always_root: false,
            show_path: true,
            breadcrumbs: true,
            column_header: true,
            status_bar: true,
            status_fields: StatusFields::default(),
            hidden_overlay: true,
            icons: IconOptions::default(),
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
    pub(crate) fn shows_name(&self, name: &std::ffi::OsStr) -> bool {
        self.show_dots
            || !listing::SEPARATE_DOT_FILTER
            || !name.as_encoded_bytes().starts_with(b".")
    }

    pub(super) fn for_source(mut self, remote: bool) -> Self {
        // Unix and SFTP already classify dot names as hidden. Only local Windows
        // listings have a separate switch for ordinary names beginning with a dot.
        self.show_dots |= !listing::has_attributes(remote);
        self
    }
}

/// Keep navigation glyphs and selection tints on the same blue scale.
pub(crate) fn file_accent(cx: &App) -> Hsla {
    use gpui_kit::component::{blue_400, blue_600};
    let theme = cx.theme();
    let blue = if theme.is_dark() {
        blue_400()
    } else {
        blue_600()
    };
    theme.primary.blend(blue.opacity(0.75))
}

impl FilePane {
    pub(super) fn entry_name(&self, path: &Path, folder: bool) -> SharedString {
        let options = self.options;
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        if !folder
            && self.branch_view()
            && let Some(dir) = path
                .parent()
                .and_then(|parent| parent.strip_prefix(&self.folder.path).ok())
            && !dir.as_os_str().is_empty()
        {
            return format!("{name}  ·  {}", self.folder.source.display_path(dir)).into();
        }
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
    pub(super) fn role(self, selected: bool, marked: bool) -> Option<RowStyle> {
        match (selected, marked) {
            (true, true) => Some(self.both),
            (true, false) => Some(self.cursor),
            (false, true) => Some(self.marked),
            _ => None,
        }
    }

    /// Keep a constant border and icon slot when the cursor moves.
    pub fn row<T: Styled>(self, row: T, selected: bool, marked: bool, active: bool, cx: &App) -> T {
        let border = if selected {
            Self::outline(active, cx)
        } else {
            Hsla::transparent_black()
        };
        let row = row.border_1().border_color(border);
        match self.role(selected, marked) {
            Some(style) => row.bg(Self::surface(style, active, cx)),
            None => row,
        }
    }

    pub(super) fn outline(active: bool, cx: &App) -> Hsla {
        if active {
            cx.theme()
                .list_active_border
                .opacity(if cx.theme().is_dark() { 0.80 } else { 0.98 })
        } else {
            cx.theme().border.opacity(0.70)
        }
    }

    pub(super) fn surface(style: RowStyle, active: bool, cx: &App) -> Hsla {
        let theme = cx.theme();
        let (bg, alpha) = match style.fill {
            Fill::Plain => (theme.background, 0.62),
            Fill::Subtle => (theme.muted, 0.64),
            Fill::Highlight => (theme.list_active, 0.76),
        };
        bg.opacity(if active { alpha } else { alpha * 0.66 })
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
        self.style_name(name, selected, marked, hidden, cx)
    }

    pub(crate) fn style_name(
        self,
        name: Div,
        selected: bool,
        marked: bool,
        hidden: bool,
        cx: &App,
    ) -> Div {
        let theme = cx.theme();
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

pub(super) fn attribute_overlay(cx: &App) -> impl IntoElement + use<> {
    div()
        .id("attribute-overlay")
        .test_support()
        .absolute()
        .bottom_0()
        .right_0()
        .size_1()
        .rounded_full()
        .bg(cx.theme().muted_foreground)
}
