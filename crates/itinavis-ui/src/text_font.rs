use super::*;
use crate::terminal::FONT_SAMPLE;
use gpui_kit::component::{
    IndexPath,
    select::{SearchableVec, SelectItem, SelectState},
};

#[derive(Clone)]
pub(crate) struct FontFamily(Option<String>);

impl SelectItem for FontFamily {
    type Value = Option<String>;

    fn value(&self) -> &Self::Value {
        &self.0
    }

    fn title(&self) -> SharedString {
        self.0
            .clone()
            .unwrap_or_else(|| label("terminal.options.default"))
            .into()
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let family = self.0.as_deref().unwrap_or(&cx.theme().mono_font_family);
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
                    .id(self.0.as_ref().map_or_else(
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
    win: &mut Window,
    cx: &mut App,
) -> FontPicker {
    let fonts: Vec<_> = std::iter::once(FontFamily(None))
        .chain(installed.into_iter().map(|name| FontFamily(Some(name))))
        .collect();
    let selected = fonts.iter().position(|font| font.0 == *family);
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
