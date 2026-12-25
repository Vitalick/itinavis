use crate::motion::{Pointer, mix};
use crate::{control, field_style};
use gpui::*;
use gpui_kit::component::{
    ActiveTheme, Sizable,
    select::{Select, SelectDelegate, SelectItem, SelectState},
};

/// The underlying SelectState retains the list, text search and keyboard focus.
#[derive(IntoElement)]
pub struct ChoiceField<D: SelectDelegate + 'static>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    state: Entity<SelectState<D>>,
    id: ElementId,
    name: SharedString,
    disabled: bool,
}

impl<D: SelectDelegate + 'static> ChoiceField<D>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    pub fn new(
        state: &Entity<SelectState<D>>,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
    ) -> Self {
        Self {
            state: state.clone(),
            id: id.into(),
            name: name.into(),
            disabled: false,
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}
impl<D: SelectDelegate + 'static> RenderOnce for ChoiceField<D>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let select = Select::new(&self.state)
            .id(self.id)
            .small()
            .accessibility_label(self.name)
            .disabled(self.disabled);
        let id = ElementId::from(("choice-field", self.state.entity_id()));
        let field = div().id(id.clone()).w_full().min_w_0();
        if self.disabled {
            return field.child(select.border_color(control::edge(cx)));
        }
        let (state, [hover, press]) = Pointer::attach(id, window, cx);
        let t = cx.theme();
        let fill = mix(
            mix(control::fill(cx), t.button_hover, hover),
            t.button_active,
            press,
        );
        Pointer::press(field, state.clone(), cx)
            .on_hover(move |over, _, cx| {
                Pointer::change(&state, Some(*over), (!*over).then_some(false), cx)
            })
            .child(field_style(select, cx).bg(fill).border_color(mix(
                control::edge(cx),
                t.input,
                hover,
            )))
    }
}
