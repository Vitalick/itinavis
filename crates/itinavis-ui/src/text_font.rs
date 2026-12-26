use super::*;
use crate::{controls::Checkbox, terminal::FONT_SAMPLE};
use gpui_kit::component::{
    IndexPath,
    select::{SearchableVec, SelectItem, SelectState},
};
use itinavis_ui_components::ligature_features;

const OPERATORS: &str = "->  !=  ===  =>  <=  >=";

// A font can support liga for prose or calt for other contextual shapes.
// Check the glyphs produced by the same shaper that draws the selected face.
fn ligature_sample(font: &Font, win: &Window) -> Option<&'static str> {
    fn ids(line: &ShapedLine) -> impl Iterator<Item = GlyphId> + '_ {
        line.runs.iter().flat_map(|run| &run.glyphs).map(|g| g.id)
    }

    let system = win.text_system();
    let changes_glyphs = |text: &'static str| {
        let shape = |enabled| {
            let mut font = font.clone();
            font.features = ligature_features(enabled);
            let run = TextRun {
                font,
                len: text.len(),
                ..Default::default()
            };
            system.shape_line(text.into(), px(16.), &[run], None)
        };
        // DirectWrite can return the same face under different font IDs
        // for feature variants. Compare glyphs and check coverage directly.
        ids(&shape(false)).ne(ids(&shape(true))) && {
            let id = system.resolve_font(font);
            text.chars()
                .all(|ch| system.advance(id, px(16.), ch).is_ok())
        }
    };
    [
        OPERATORS,
        "==  !==  <-  <->  :=  ::",
        "&&  ||  ++  --  **  //",
        ">>  <<  <>  |>  <|  ~>",
        "=>=  <=>  -->  ==>  >>>",
        "/*  */  /=  ~=  ??  ?.",
    ]
    .into_iter()
    .find(|sample| changes_glyphs(sample))
}

pub(crate) fn ligatures(
    mut font: Font,
    enabled: bool,
    win: &Window,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Div {
    let sample = ligature_sample(&font, win);
    // Keep the user's preference when switching to an unsupported face.
    let checked = enabled && sample.is_some();
    font.features = ligature_features(checked);
    div()
        .flex()
        .flex_wrap()
        .gap_2()
        .items_center()
        .child(
            Checkbox::new("editor.appearance.ligatures")
                .label(label("editor.appearance.ligatures"))
                .checked(checked)
                .disabled(sample.is_none())
                .on_change(on_change),
        )
        .child(
            div()
                .id("ligature-sample")
                .test_support()
                .font(font)
                .text_size(rems(1.125))
                .whitespace_nowrap()
                .child(sample.unwrap_or(OPERATORS)),
        )
}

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
