use super::*;
use gpui_kit::{AnyWindowHandle, AsyncApp};
use image::GenericImageView;

#[test]
#[ignore = "Run alone on Windows with D3D11 and the import plugin"]
fn sidebar_en() {
    workspace_snapshots(Sample::Sidebar("en"));
}

#[test]
#[ignore = "Run alone on Windows with D3D11 and the import plugin"]
fn sidebar_ru() {
    workspace_snapshots(Sample::Sidebar("ru"));
}

pub(super) async fn check(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    output: &Path,
    language: &str,
) -> Result<(), String> {
    cx.update_window(window, |_, win, _| win.resize(size(px(1200.), px(720.))))
        .map_err(|e| e.to_string())?;
    for id in [
        "server-button",
        "pin-servers",
        "plugin-button-import:sources",
        "plugin-pin-import:sources",
    ] {
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(id, cx);
            win.simulate_mouse_move(point(px(0.), px(0.)), cx);
        })
        .map_err(|e| e.to_string())?;
    }
    cx.background_executor()
        .timer(Duration::from_millis(260))
        .await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let rail = win.find("workspace-rail").bounds();
        let panel = win.find("plugin-panel-import:sources").bounds();
        let bottom = win.find("plugin-row-undo-import:sources").bounds().bottom() + win.rem_size();
        let edge = |v: gpui_kit::Pixels| (f32::from(v) * win.scale_factor()).round() as u32;
        win.render_to_image()
            .map_err(|e| e.to_string())?
            .view(
                edge(rail.left()),
                edge(rail.top()),
                edge(panel.right() - rail.left()),
                edge(bottom - rail.top()),
            )
            .to_image()
            .save(output.join(format!("plugin-sidebar-{language}.png")))
            .map_err(|e| e.to_string())
    })
    .map_err(|e| e.to_string())?
}
