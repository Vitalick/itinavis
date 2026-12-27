//! File browser chrome is independent of navigation, sorting and the current source.
use super::*;

/// Presentation of one file tab. Selecting a style never changes directories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileDesign {
    #[default]
    Classic,
    Explorer,
    Finder,
    Places,
}

impl FileDesign {
    pub const ALL: [Self; 4] = [Self::Classic, Self::Explorer, Self::Finder, Self::Places];

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Classic => "files.style.classic",
            Self::Explorer => "files.style.explorer",
            Self::Finder => "files.style.finder",
            Self::Places => "files.style.places",
        }
    }
}

impl FilePane {
    pub fn design(&self) -> FileDesign {
        self.design.unwrap_or(self.options.design)
    }

    pub fn design_override(&self) -> Option<FileDesign> {
        self.design
    }

    /// Pass None to follow changes to the panel's default again.
    pub fn set_design(&mut self, design: Option<FileDesign>, cx: &mut Context<Self>) {
        if self.design != design {
            self.design = design;
            self.places_hidden = false;
            self.reconcile_parent_cursor(cx);
            self.reset_cursor_motion();
            self.scroll_to_cursor();
            cx.notify();
        }
    }

    pub(super) fn places_available(&self, width: f32, compact: bool) -> bool {
        !compact && width >= 40. && (self.is_computer() || self.navigation() != Navigation::Tree)
    }

    pub(super) fn content(&self, places: bool, cx: &Context<Self>) -> AnyElement {
        let listing = if self.is_computer() {
            self.computer_view(cx)
        } else {
            self.navigation_view(cx)
        };
        if !places {
            return listing;
        }
        div()
            .flex()
            .flex_1()
            .items_stretch()
            .min_h_0()
            .min_w_0()
            .child(self.places_sidebar(cx))
            .child(listing)
            .into_any_element()
    }
}
