use super::*;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};

#[derive(Default, Clone, Copy, PartialEq)]
enum Fill {
    #[default]
    Grid,
    White,
    Black,
    Custom,
}

#[derive(Default)]
pub(super) struct Background {
    mode: Fill,
    picker: Option<Entity<ColorPickerState>>,
    color: Option<Hsla>,
}

impl PreviewPane {
    pub(super) fn prepare_picker(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.background.picker.is_some() {
            return;
        }
        let picker = cx.new(|cx| ColorPickerState::new(win, cx).default_value(rgb(0x788797)));
        cx.subscribe(&picker, |pane, _, ColorPickerEvent::Change(value), cx| {
            if let Some(mut color) = *value {
                color.a = 1.;
                pane.background.color = Some(color);
                pane.background.mode = Fill::Custom;
                cx.notify();
            }
        })
        .detach();
        self.background.picker = Some(picker);
    }

    pub(super) fn background_controls(&self, cx: &Context<Self>) -> AnyElement {
        let picker = self.background.picker.as_ref().unwrap();
        div()
            .flex()
            .items_center()
            .gap_1()
            .children(
                [
                    (Fill::Grid, "viewer.background.grid"),
                    (Fill::White, "viewer.background.white"),
                    (Fill::Black, "viewer.background.black"),
                ]
                .map(|(fill, key)| {
                    Button::new(key)
                        .small()
                        .label(label(key))
                        .selected(self.background.mode == fill)
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            pane.background.mode = fill;
                            cx.notify();
                        }))
                }),
            )
            .child(
                ColorPicker::new(picker)
                    .small()
                    .label(label("viewer.background.custom")),
            )
            .into_any_element()
    }
}

impl Background {
    pub(super) fn paint(&self) -> AnyElement {
        let color: Hsla = match self.mode {
            Fill::White | Fill::Grid => rgb(0xffffff).into(),
            Fill::Black => rgb(0).into(),
            Fill::Custom => self.color.unwrap_or_else(|| rgb(0x788797).into()),
        };
        div()
            .absolute()
            .inset_0()
            .bg(color)
            .when(self.mode == Fill::Grid, |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        |bounds, _, win, _| {
                            let width = f32::from(bounds.size.width);
                            let height = f32::from(bounds.size.height);
                            // Keep the number of GPU quads bounded on large displays.
                            let side = (width.max(height) / 120.).ceil().max(12.);
                            for y in 0..(height / side).ceil() as usize {
                                for x in (y % 2..(width / side).ceil() as usize).step_by(2) {
                                    let left = x as f32 * side;
                                    let top = y as f32 * side;
                                    let rect = Bounds::new(
                                        bounds.origin + point(px(left), px(top)),
                                        size(
                                            px((width - left).min(side)),
                                            px((height - top).min(side)),
                                        ),
                                    );
                                    win.paint_quad(fill(rect, rgb(0xd0d0d0)));
                                }
                            }
                        },
                    )
                    .size_full(),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Content, Fill, PreviewPane};
    use gpui_kit::{AppContext, TestAppContext, hsla, px, size, test::TestWindowExt};
    use std::sync::Arc;

    #[gpui_kit::test]
    async fn svg_draft_switches_views_and_preserves_the_picked_backdrop(cx: &mut TestAppContext) {
        let (window, pane) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, |_, cx| {
                    cx.new(|_| PreviewPane::new(Arc::default()))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(1100.), px(760.)));
        let xml = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 8">
            <rect width="8" height="8" fill="red"/></svg>"#;
        pane.update(cx, |p, cx| {
            p.show_draft(None, "icon.svg".into(), xml.into(), cx)
        });
        cx.run_until_parked();
        let click = |cx: &mut TestAppContext, action: &'static str| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find(action).visible());
                win.click(action, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        assert!(cx.update(|cx| pane.read(cx).background.mode == Fill::Grid));
        for (action, expected) in [
            ("viewer.background.white", Fill::White),
            ("viewer.background.black", Fill::Black),
            ("viewer.background.grid", Fill::Grid),
        ] {
            click(cx, action);
            assert!(cx.update(|cx| pane.read(cx).background.mode == expected));
        }
        let custom = hsla(0.5, 0.6, 0.7, 1.);
        cx.update_window(window, |_, win, cx| {
            let picker = pane.read(cx).background.picker.clone().unwrap();
            picker.update(cx, |state, cx| state.select_color(custom, win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        click(cx, "svg-xml");
        cx.update(|cx| {
            let p = pane.read(cx);
            assert!(matches!(&p.content, Content::Ready { body, .. } if body.as_str() == xml));
            assert!(p.can_edit());
        });
        click(cx, "svg-image");
        cx.update(|cx| {
            let p = pane.read(cx);
            assert!(matches!(&p.content, Content::Picture(_)));
            assert!(p.background.mode == Fill::Custom);
            assert_eq!(p.background.color, Some(custom));
        });
    }
}
