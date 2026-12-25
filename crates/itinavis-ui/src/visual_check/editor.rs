//! Check the localized toolbar at native font metrics and fractional DPI.
use super::*;
use gpui_kit::{AnyWindowHandle, AsyncApp, Entity};
use image::GenericImageView;

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn toolbar_en() {
    workspace_snapshots(Sample::Editor("en"));
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn toolbar_ru() {
    workspace_snapshots(Sample::Editor("ru"));
}

pub(super) async fn check(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    workspace: &Entity<Workspace>,
    output: &Path,
    language: &str,
) -> Result<(), String> {
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| w.edit_document(true, win, cx));
    })
    .map_err(|e| e.to_string())?;
    for width in [2360, 1800, 1520, 1300, 1080, 920, 780, 640] {
        cx.update_window(window, |_, win, _| {
            win.resize(size(px(width as f32), px(720.)))
        })
        .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let bar = win.find("editor-toolbar").bounds();
            let preview = win.find("editor.preview").bounds();
            let close = win.find("editor.close").bounds();
            let scale = win.scale_factor();
            let edge = |v: gpui_kit::Pixels| (f32::from(v) * scale).round() as u32;
            let image = win.render_to_image().map_err(|e| e.to_string())?;
            image
                .view(
                    edge(bar.left()),
                    edge(bar.top()),
                    edge(bar.size.width),
                    edge(bar.size.height),
                )
                .to_image()
                .save(output.join(format!("editor-{width}-{language}.png")))
                .map_err(|e| e.to_string())?;
            if edge(close.right()) > edge(bar.right()) {
                return Err(format!("Clipped toolbar at {width}: {bar:?}, {close:?}"));
            }
            win.click("editor.preview", cx);
            win.render_frame(cx);
            assert_eq!(win.find("editor.preview").bounds(), preview);
            win.click("editor.edit", cx);
            Ok(())
        })
        .map_err(|e| e.to_string())??;
    }
    Ok(())
}
