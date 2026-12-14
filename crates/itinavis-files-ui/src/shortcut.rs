use super::*;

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
