use super::*;
use gpui_kit::component::input::InputEvent;

struct ColorForm {
    foreground: Entity<InputState>,
    background: Entity<InputState>,
}

impl ColorForm {
    fn new(scheme: Scheme, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = palette(scheme, cx).plain();
        let mut field = |color| {
            let input =
                cx.new(|cx| InputState::new(win, cx).default_value(format!("#{color:06X}")));
            cx.subscribe(&input, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            input
        };
        Self {
            foreground: field(current.foreground()),
            background: field(current.background()),
        }
    }

    fn value(&self, cx: &App) -> Option<Scheme> {
        Scheme::custom(
            self.foreground.read(cx).value().trim(),
            self.background.read(cx).value().trim(),
        )
    }
}

impl Render for ColorForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = |key: &'static str, input: &Entity<InputState>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(label(key))
                .child(Input::new(input).small().id(key).aria_label(label(key)))
        };
        let scheme = self.value(cx);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(field("base_text", &self.foreground))
                    .child(field("base_bg", &self.background)),
            )
            .child(
                div()
                    .text_color(if scheme.is_some() {
                        cx.theme().muted_foreground
                    } else {
                        cx.theme().danger
                    })
                    .child(label("terminal_contrast")),
            )
            .when_some(scheme, |d, scheme| d.child(preview(scheme, cx)))
    }
}

fn edit<T: 'static>(
    scheme: Scheme,
    change: fn(&mut T, Scheme),
    win: &mut Window,
    cx: &mut Context<T>,
) {
    let owner = cx.weak_entity();
    let form = cx.new(|cx| ColorForm::new(scheme, win, cx));
    win.open_alert_dialog(cx, move |dialog, _, _| {
        let owner = owner.clone();
        let form = form.clone();
        dialog
            .confirm()
            .title(label("terminal_custom"))
            .button_props(commands::buttons("apply"))
            .child(form.clone())
            .on_ok(move |_, _, cx| {
                let Some(scheme) = form.read(cx).value(cx) else {
                    return false;
                };
                let _ = owner.update(cx, |owner, cx| {
                    change(owner, scheme);
                    cx.notify();
                });
                true
            })
    });
}

pub(crate) fn custom_button<T: 'static>(
    scheme: Scheme,
    change: fn(&mut T, Scheme),
    cx: &Context<T>,
) -> Button {
    let mut name = label("terminal_custom");
    if let Some((fg, bg)) = scheme.custom_rgb() {
        name.push_str(&format!("  #{fg:06X} / #{bg:06X}"));
    }
    Button::new("terminal-custom")
        .small()
        .label(name)
        .on_click(cx.listener(move |_, _, win, cx| edit(scheme, change, win, cx)))
}
