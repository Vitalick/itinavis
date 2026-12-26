use super::*;
use gpui_kit::base::input::{
    HighlightStyleResolver, InputEditorStyle, SharedHighlightStyleResolver,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct EditorAppearance {
    pub family: Option<String>,
    pub size: u16,
    pub weight: u16,
    pub italic: bool,
    pub line_spacing: u16,
    pub ligatures: bool,
    pub foreground: Option<u32>,
    pub background: Option<u32>,
    pub selection: Option<u32>,
    pub keyword: Option<u32>,
    pub string: Option<u32>,
    pub comment: Option<u32>,
}

impl Default for EditorAppearance {
    fn default() -> Self {
        Self {
            family: None,
            size: 14,
            weight: 400,
            italic: false,
            line_spacing: 150,
            ligatures: true,
            foreground: None,
            background: None,
            selection: None,
            keyword: None,
            string: None,
            comment: None,
        }
    }
}

struct SyntaxColors {
    theme: SharedHighlightStyleResolver,
    keyword: Option<u32>,
    string: Option<u32>,
    comment: Option<u32>,
}

impl HighlightStyleResolver for SyntaxColors {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let style = self.theme.style(name);
        let color = match name.split('.').next()? {
            "keyword" | "function_builtin" | "conditional" => self.keyword,
            "string" => self.string,
            "comment" => self.comment,
            _ => None,
        };
        if let Some(color) = color {
            Some(HighlightStyle {
                color: Some(rgb(color).into()),
                ..style.unwrap_or_default()
            })
        } else {
            style
        }
    }
}

impl EditorAppearance {
    pub(crate) fn colors(&self, cx: &App) -> InputEditorStyle {
        let theme = cx.theme();
        let fallback = theme.highlight_theme.clone();
        let foreground = self.foreground.map_or(theme.foreground, |v| rgb(v).into());
        let background = self.background.map_or_else(
            || {
                theme
                    .highlight_theme
                    .style
                    .editor_background
                    .unwrap_or(theme.background)
            },
            |v| rgb(v).into(),
        );
        InputEditorStyle {
            foreground,
            background,
            muted_foreground: foreground.opacity(0.65),
            selection: self
                .selection
                .map_or(theme.selection, |v| Hsla::from(rgb(v)).opacity(0.48)),
            caret: foreground,
            border: theme.border,
            editor_gutter_background: Some(background),
            editor_active_line: Some(foreground.opacity(0.045)),
            highlight_styles: Arc::new(SyntaxColors {
                theme: fallback,
                keyword: self.keyword,
                string: self.string,
                comment: self.comment,
            }),
            fold_icon_renderer: Some(std::rc::Rc::new(|ix, folded| {
                Button::new(("fold-icon", ix))
                    .ghost()
                    .xsmall()
                    .icon(if folded {
                        assets::IconName::ChevronRight
                    } else {
                        assets::IconName::ChevronDown
                    })
                    .accessibility_label(label(if folded {
                        "editor.unfold"
                    } else {
                        "editor.fold"
                    }))
                    .into_any_element()
            })),
            ..Default::default()
        }
    }

    pub(crate) fn render_editor(
        &self,
        state: &Entity<EditorState>,
        readonly: bool,
        cx: &App,
    ) -> Div {
        let colors = self.colors(cx);
        let size = px(f32::from(self.size.clamp(8, 48)));
        let editor = Editor::new(state)
            .h(relative(1.))
            .readonly(readonly)
            .font_family(
                self.family
                    .as_deref()
                    .unwrap_or(itinavis_ui_components::CODE_FONT)
                    .to_owned(),
            )
            .font_features(itinavis_ui_components::ligature_features(self.ligatures))
            .text_size(size)
            .line_height(size * (f32::from(self.line_spacing.clamp(100, 250)) / 100.))
            .font_weight(FontWeight(f32::from(self.weight.clamp(100, 900))))
            .when(self.italic, |e| e.italic())
            .bg(colors.background)
            .text_color(colors.foreground);
        let input = state.clone();
        // The component supplies its theme during layout. Project only this
        // editor's palette before its text and selection are painted.
        div()
            .size_full()
            .relative()
            .child(
                canvas(
                    move |_, _, cx| {
                        input.update(cx, |state, _| state.set_editor_style(colors.clone()))
                    },
                    |_, _, _, _| {},
                )
                .absolute(),
            )
            .child(editor)
    }
}
