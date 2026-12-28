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

/// Choose artwork from the action key, never the translated label. GPUI
/// paints check marks in the icon column, so toggles keep that slot free.
pub(crate) fn action_icon(
    key: &str,
    item: gpui_kit::component::menu::PopupMenuItem,
) -> gpui_kit::component::menu::PopupMenuItem {
    use crate::assets::IconName as Icon;
    let icon = match key {
        "server.actions.cut" | "snippet.cut" => Icon::Scissors,
        "server.actions.copy"
        | "snippet.copy"
        | "common.copy"
        | "terminal.history.block_copy"
        | "terminal.history.copy"
        | "terminal.history.copy_rows" => Icon::Copy,
        "server.actions.paste"
        | "snippet.paste"
        | "snippet.paste_root"
        | "snippet.insert"
        | "terminal.paste.title" => Icon::ClipboardPaste,
        "server.actions.copy_path" => Icon::Link,
        "server.actions.duplicate" => Icon::CopyPlus,
        "server.actions.find" | "terminal.history.find" => Icon::Search,
        "server.actions.next" => Icon::ArrowDownToLine,
        "server.actions.properties" | "ssh.prompt.edit" => Icon::Pencil,
        "server.actions.export" => Icon::Save,
        "server.actions.shortcuts" => Icon::ExternalLink,
        "server.actions.reset" | "server.catalog.reset_order" | "terminal.font_size.reset" => {
            Icon::RotateCcw
        }
        "server.actions.tabs" => Icon::PanelsTopLeft,
        "server.open.ssh" => Icon::Terminal,
        "server.open.pair" => Icon::Rows2,
        "server.actions.sftp" => Icon::FolderOpen,
        "server.actions.transfer" => Icon::ArrowRightLeft,
        "server.actions.window" => Icon::AppWindow,
        "server.actions.group" => Icon::Columns2,
        "legacy.xml.title" => Icon::FileCode,
        "legacy.text.title" | "legacy.pick" => Icon::FileInput,
        "legacy.undo.action" => Icon::Undo,
        "server.catalog.default_settings" => Icon::Settings,
        "ssh.sidebar.window" => Icon::AppWindow,
        "server.actions.expand" | "snippet.expand_all" => Icon::ChevronDown,
        "server.actions.collapse" | "snippet.collapse_all" => Icon::ChevronRight,
        "snippet.send_active"
        | "snippet.send_all"
        | "snippet.send_groups"
        | "snippet.send_visible" => Icon::Send,
        "snippet.delete" | "ssh.profile.remove" | "terminal.history.clear" => Icon::Trash,
        "keyring.title" => Icon::KeyRound,
        "ssh.sidebar.left" => Icon::PanelLeft,
        "ssh.sidebar.right" => Icon::PanelRight,
        "bookmarks.up" => Icon::ArrowUp,
        "bookmarks.down" => Icon::ArrowDown,
        "common.rename" => Icon::TextCursorInput,
        "common.refresh" => Icon::RefreshCw,
        "terminal.font_size.increase" => Icon::ZoomIn,
        "terminal.font_size.decrease" => Icon::ZoomOut,
        _ => return item,
    };
    item.icon(icon)
}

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
