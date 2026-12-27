use super::desktop::{DesktopMenu, NativeMenu};
use gpui_kit::{
    App, KeyBinding, Pixels, Point,
    base::input::{InputBaseState, InputModeKind},
    component::{
        WindowExt,
        input::{AnyInputState, default_context_menu},
        menu::ShowContextMenu,
        native_menu,
    },
};

pub(crate) fn bind_context_menu(cx: &mut App) {
    // GPUI Kit already binds Shift+F10 to the focused control's menu.
    cx.bind_keys([KeyBinding::new("menu", ShowContextMenu, None)]);
    NativeMenu::bind_context_menu_key(cx);

    // Plain text inputs have native editing menus instead of ContextMenuExt.
    // Let custom menus (notably the command bar) handle the action first.
    cx.on_action(|_: &ShowContextMenu, cx| {
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, win, cx| {
                    let Some(input) = win.focused_input(cx) else {
                        return;
                    };
                    let menu = match input {
                        AnyInputState::Input(input) => edit_menu(input.read(cx)),
                        AnyInputState::Textarea(input) => edit_menu(input.read(cx)),
                        AnyInputState::Editor(input) => edit_menu(input.read(cx)),
                        AnyInputState::Otp(_) => None,
                    };
                    if let Some((menu, anchor)) = menu {
                        menu.show(anchor, win, cx);
                    }
                });
            });
        }
    });
}

fn edit_menu<M: InputModeKind>(
    input: &InputBaseState<M>,
) -> Option<(native_menu::NativeMenu, Point<Pixels>)> {
    let capabilities = input.context_menu_capabilities();
    if capabilities.is_disabled() {
        return None;
    }
    let bounds = input
        .prepaint_caret_geometry()
        .map_or_else(|| input.input_bounds(), |caret| caret.cursor_bounds());
    Some((
        default_context_menu(native_menu::NativeMenu::new(), capabilities),
        bounds.bottom_left(),
    ))
}
