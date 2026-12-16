use crate::Button;
use gpui::{Action, App, IntoElement, ParentElement, RenderOnce, SharedString, Window};
use gpui_kit::component::{
    button::{ButtonVariant, ButtonVariants},
    dialog::{Cancel, Confirm, DialogFooter},
};

/// A confirmation footer dispatching Kit's dialog actions on the owning
/// dialog even when another control or window currently has focus.
#[derive(IntoElement)]
pub struct DialogButtons {
    ok: SharedString,
    cancel: SharedString,
    variant: ButtonVariant,
}

impl DialogButtons {
    pub fn new(ok: impl Into<SharedString>, cancel: impl Into<SharedString>) -> Self {
        Self {
            ok: ok.into(),
            cancel: cancel.into(),
            variant: ButtonVariant::Primary,
        }
    }
    pub fn ok_variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl RenderOnce for DialogButtons {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut action = |id: &'static str, text: SharedString, command: Box<dyn Action>| {
            let focus = window
                .use_keyed_state(
                    if id == "ok" {
                        "dialog-confirm-focus"
                    } else {
                        "dialog-cancel-focus"
                    },
                    cx,
                    |_, cx| cx.focus_handle(),
                )
                .read(cx)
                .clone();
            Button::new(id)
                .label(text)
                .track_focus(&focus)
                .on_click(move |_, win, cx| focus.dispatch_action(&*command, win, cx))
        };
        DialogFooter::new()
            .child(action("cancel", self.cancel, Box::new(Cancel)))
            .child(
                action("ok", self.ok, Box::new(Confirm { secondary: false }))
                    .with_variant(self.variant),
            )
    }
}
