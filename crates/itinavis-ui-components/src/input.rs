//! Style the actual Kit frame so text layout, focus, IME and hit testing
//! still belong to the editor. No additional focusable container is needed.
use crate::{control, field_style};
use gpui::{
    App, DefiniteLength, ElementId, Entity, IntoElement, RenderOnce, SharedString, Styled, Window,
};
use gpui_kit::component::{
    Sizable, Size,
    input::{Input as KitInput, InputState, Textarea as KitTextarea, TextareaState},
};

pub type Input = Field<KitInput>;
pub type Textarea = Field<KitTextarea>;

#[derive(IntoElement)]
pub struct Field<T: IntoElement + Styled + 'static> {
    inner: T,
    disabled: bool,
}

impl<T: IntoElement + Styled + Sizable + 'static> Sizable for Field<T> {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.inner = self.inner.with_size(size);
        self
    }
}

impl<T: IntoElement + Styled + 'static> RenderOnce for Field<T> {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.disabled {
            self.inner.border_color(control::edge(cx))
        } else {
            field_style(self.inner, cx)
        }
    }
}

impl Input {
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            inner: KitInput::new(state),
            disabled: false,
        }
    }
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.inner = self.inner.id(id);
        self
    }
    pub fn aria_label(mut self, text: impl Into<SharedString>) -> Self {
        self.inner = self.inner.aria_label(text);
        self
    }
    pub fn cleanable(mut self, show_clear_button: bool) -> Self {
        self.inner = self.inner.cleanable(show_clear_button);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.inner = self.inner.disabled(disabled);
        self
    }
    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.inner = self.inner.prefix(prefix);
        self
    }
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.inner = self.inner.suffix(suffix);
        self
    }
}

impl Textarea {
    pub fn new(state: &Entity<TextareaState>) -> Self {
        Self {
            inner: KitTextarea::new(state),
            disabled: false,
        }
    }
    pub fn aria_label(mut self, text: impl Into<SharedString>) -> Self {
        self.inner = self.inner.aria_label(text);
        self
    }
    pub fn readonly(mut self, readonly: bool) -> Self {
        self.inner = self.inner.readonly(readonly);
        self
    }
    pub fn h(mut self, height: impl Into<DefiniteLength>) -> Self {
        self.inner = self.inner.h(height);
        self
    }
}
