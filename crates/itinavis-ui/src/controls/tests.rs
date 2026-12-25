use crate::{Button, Input, InputState, icons, settings::Appearance};
use gpui_kit::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    TestAppContext, TestSupportExt, Window,
    component::{ActiveTheme, Sizable, input::TextareaState},
    div, point, px, size,
    test::TestWindowExt,
};
use itinavis_ui_components::{ButtonGroup, Textarea};

struct Controls {
    search: Entity<InputState>,
    draft: Entity<TextareaState>,
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .p_4()
            .gap_2()
            .child(Button::new("regular").small().label("Regular"))
            .child(
                ButtonGroup::new("actions")
                    .small()
                    .child(Button::new("first").label("First"))
                    .child(Button::new("last").label("Last")),
            )
            .child(Input::new(&self.search).small().id("search"))
            .child(
                div()
                    .id("draft")
                    .test_support()
                    .child(Textarea::new(&self.draft).small()),
            )
    }
}

#[gpui_kit::test]
async fn fields_and_joined_buttons_share_the_button_surface(cx: &mut TestAppContext) {
    let (window, _) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            icons::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                cx.new(|cx| Controls {
                    search: cx.new(|cx| InputState::new(win, cx)),
                    draft: cx.new(|cx| TextareaState::new(win, cx)),
                })
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(420.), px(300.)));
    cx.update_window(window, |_, win, cx| {
        for appearance in [Appearance::Light, Appearance::Dark] {
            appearance.apply(win, cx);
            win.simulate_mouse_move(point(px(1.), px(1.)), cx);
            win.render_frame(cx);
            let quads = win.painted_quads();
            for id in ["regular", "first", "last", "search", "draft"] {
                let center = win.find(id).bounds().scale(win.scale_factor()).center();
                let mut layers = quads.iter().filter(|q| q.bounds.contains(&center));
                assert!(
                    layers
                        .clone()
                        .any(|q| q.background.as_solid() == Some(cx.theme().button.opacity(0.86))),
                    "fill of {id}"
                );
                assert!(
                    layers.any(|q| q.border_color == cx.theme().border.opacity(0.58)
                        && q.border_widths.top.0 > 0.),
                    "edge of {id}"
                );
            }
        }
        win.click("search", cx);
        win.input("draft", cx);
        assert_eq!(win.find("search").focused(), Some(true));
    })
    .unwrap();
}
