use super::*;

/// Use stable action names so localized captions and shortcut overrides
/// do not affect the icon. System-owned menus retain their native artwork.
pub(crate) fn file_menu_item(action: &str, shortcut: &str) -> PopupMenuItem {
    use gpui_kit::assets::IconName as Icon;
    let item = if shortcut.is_empty() {
        PopupMenuItem::new(label(action))
    } else {
        menu_item(label(action), shortcut, None)
    };
    let icon = match action {
        "common.open" | "files.open_desktop" | "settings.context_menu.open" => Icon::FolderOpen,
        "files.rename" => Icon::TextCursorInput,
        "batch.title" => Icon::PencilLine,
        "common.preview" => Icon::Eye,
        "common.edit" => Icon::Pencil,
        "transfer.actions.copy_to" => Icon::CopyPlus,
        "transfer.actions.move_to" => Icon::FolderInput,
        "files.mkdir" => Icon::FolderPlus,
        "common.delete" => Icon::Trash,
        "common.copy" | "search.results.copy" | "search.results.copy_all" => Icon::Copy,
        "files.paste" => Icon::ClipboardPaste,
        "common.refresh" => Icon::RefreshCw,
        "properties.copy_path" => Icon::Link,
        "properties.title" => Icon::FileBadge,
        "usage.analysis.open_tab" | "usage.map.title" => Icon::ChartPie,
        "terminal.directory.here" => Icon::Terminal,
        "files.reveal_desktop" | "files.reveal_finder" | "search.results.reveal" => {
            Icon::FolderSearch
        }
        "search.results.show_panel" => Icon::PanelLeft,
        "search.results.remove" => Icon::X,
        _ => return item,
    };
    item.icon(icon)
}

/// A flexible title column keeps badges aligned even for disabled commands.
pub fn menu_item(caption: String, key: &str, reason: Option<String>) -> PopupMenuItem {
    let id = SharedString::from(format!("shortcut-{key}"));
    let key = SharedString::from(itinavis::shortcut(key));
    let mut name = caption.clone();
    if !key.is_empty() {
        name.push_str(&format!(" ({key})"));
    }
    if let Some(reason) = &reason {
        name.push_str(&format!(" · {reason}"));
    }
    let disabled = reason.is_some();
    PopupMenuItem::element(move |win, cx| {
        let theme = cx.theme();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_3()
            .pr_1()
            .id(SharedString::from(format!("menu-item-{caption}")))
            .when_some(reason.clone(), |d, text| {
                d.tooltip(move |win, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(win, cx)
                })
            })
            .child(div().flex_1().min_w_0().truncate().child(caption.clone()))
            .when(!key.is_empty(), |d| {
                d.child(
                    div()
                        .id(id.clone())
                        .test_support()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(win.rem_size() * 1.65)
                        .h(win.rem_size() * 1.32)
                        .px_1p5()
                        .rounded_sm()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.muted)
                        .text_color(if disabled {
                            theme.muted_foreground
                        } else {
                            theme.foreground
                        })
                        .text_xs()
                        .whitespace_nowrap()
                        .child(key.clone()),
                )
            })
    })
    .accessibility_label(name)
    .disabled(disabled)
}
