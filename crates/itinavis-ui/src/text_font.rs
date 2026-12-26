use super::*;
use crate::terminal::FONT_SAMPLE;
use gpui_kit::{
    Font,
    component::{
        IndexPath,
        select::{SearchableVec, SelectItem, SelectState},
    },
};
use itinavis_ui_components::CODE_FONT;
use std::borrow::Cow;

pub(crate) fn init(cx: &App) {
    let faces: [&'static [u8]; 4] = [
        include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
        include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
        include_bytes!("../fonts/JetBrainsMono-Italic.ttf"),
        include_bytes!("../fonts/JetBrainsMono-BoldItalic.ttf"),
    ];
    if let Err(error) = cx
        .text_system()
        .add_fonts(faces.into_iter().map(Cow::Borrowed).collect())
    {
        eprintln!("Could not load {CODE_FONT}: {error}");
    }
}

pub(crate) const OPERATORS: &str = "->  !=  ===  =>  <=  >=";

pub(crate) fn operators(font: Font) -> impl IntoElement + use<> {
    div()
        .id("ligature-sample")
        .test_support()
        .font(font)
        .text_size(rems(1.125))
        .whitespace_nowrap()
        .child(OPERATORS)
}

#[derive(Clone)]
pub(crate) struct FontFamily {
    name: Option<String>,
    default_family: Option<&'static str>,
}

impl SelectItem for FontFamily {
    type Value = Option<String>;

    fn value(&self) -> &Self::Value {
        &self.name
    }

    fn title(&self) -> SharedString {
        self.name
            .as_deref()
            .or(self.default_family)
            .map(|name| SharedString::from(name.to_owned()))
            .unwrap_or_else(|| label("terminal.options.default").into())
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let family = self
            .name
            .as_deref()
            .or(self.default_family)
            .unwrap_or(&cx.theme().mono_font_family);
        // Select measures its item content intrinsically, so a percentage
        // width alone would put every sample immediately after its own name.
        let title = self.title();
        div()
            .flex()
            .gap_2()
            .items_center()
            .w(rems(23.))
            .max_w_full()
            .child(
                div()
                    .id("family-name")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(title.clone())
                    .tooltip(move |win, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(win, cx)
                    }),
            )
            .child(
                div()
                    .id(self.name.as_ref().map_or_else(
                        || SharedString::from("system-font-sample"),
                        |family| format!("font-sample-{family}").into(),
                    ))
                    .test_support()
                    .w(rems(10.))
                    .flex_shrink_0()
                    .font_family(family.to_owned())
                    .whitespace_nowrap()
                    .child(FONT_SAMPLE),
            )
    }
}

pub(crate) type FontPicker = Entity<SelectState<SearchableVec<FontFamily>>>;

pub(crate) fn picker(
    family: &Option<String>,
    installed: Vec<String>,
    default_family: Option<&'static str>,
    win: &mut Window,
    cx: &mut App,
) -> FontPicker {
    let default = FontFamily {
        name: None,
        default_family,
    };
    let fonts: Vec<_> = std::iter::once(default)
        .chain(
            installed
                .into_iter()
                .filter(|name| Some(name.as_str()) != default_family)
                .map(|name| FontFamily {
                    name: Some(name),
                    default_family: None,
                }),
        )
        .collect();
    let selected = if family.is_none() || family.as_deref() == default_family {
        Some(0)
    } else {
        fonts.iter().position(|font| font.name == *family)
    };
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(fonts),
            selected.map(IndexPath::new),
            win,
            cx,
        )
        .searchable(true)
    })
}
