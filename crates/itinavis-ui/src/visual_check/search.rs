//! Render the two bars with native text metrics in an isolated profile.
use super::*;
use gpui_kit::{AnyWindowHandle, AsyncApp, Entity};
use image::GenericImageView;

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn search_en() {
    workspace_snapshots(Sample::Search("en"));
}
#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn search_ru() {
    workspace_snapshots(Sample::Search("ru"));
}

pub(super) async fn check(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    workspace: &Entity<Workspace>,
    output: &Path,
    language: &str,
) -> Result<(), String> {
    for terminal in [false, true] {
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                if terminal {
                    w.dismiss_preview();
                    let owner = cx.weak_entity();
                    let slot = w.files.get_mut(&0).unwrap();
                    slot.shell =
                        Some(cx.new(|cx| crate::terminal::Shell::for_search_snapshot(owner, cx)));
                    slot.terminal_tab = true;
                    w.select_tab(0, win, cx);
                } else {
                    w.edit_document(true, win, cx);
                }
            });
            win.render_frame(cx);
            if terminal {
                win.click(("term-search", 0usize), cx);
                win.render_frame(cx);
                win.input("warning", cx);
            } else {
                win.input("Smith, Ana\nBrooks, Alice\nSato, Ken\nReed, Denis", cx);
                win.render_frame(cx);
                win.click("editor.search.replace", cx);
                win.render_frame(cx);
                win.click("search-regex", cx);
                win.click("search-query", cx);
                win.render_frame(cx);
                win.input(r"(\w+), (\w+)", cx);
                win.click("search-replacement", cx);
                win.input("$2 $1", cx);
            }
            win.simulate_mouse_move(point(px(0.), px(0.)), cx);
        })
        .map_err(|e| e.to_string())?;
        for (width, theme, suffix) in [
            (1400., Appearance::Light, ""),
            (740., Appearance::Dark, "-narrow"),
        ] {
            cx.update_window(window, |_, win, cx| {
                theme.apply(win, cx);
                win.resize(size(px(width), px(720.)));
            })
            .map_err(|e| e.to_string())?;
            cx.background_executor()
                .timer(Duration::from_millis(330))
                .await;
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let bar = win.find("search-bar").bounds();
                let mut region = if terminal {
                    bar
                } else {
                    win.find("editor-surface").bounds()
                };
                region.size.height = bar.bottom() - region.top() + win.rem_size() * 12.;
                let edge = |v: gpui_kit::Pixels| (f32::from(v) * win.scale_factor()).round() as u32;
                let image = win.render_to_image().map_err(|e| e.to_string())?;
                let kind = if terminal { "terminal" } else { "editor" };
                image
                    .view(
                        edge(region.left()),
                        edge(region.top()),
                        edge(region.size.width),
                        edge(region.size.height),
                    )
                    .to_image()
                    .save(output.join(format!("search-{kind}{suffix}-{language}.png")))
                    .map_err(|e| e.to_string())?;
                if edge(win.find("search-close").bounds().right()) > edge(bar.right()) {
                    return Err(format!("Clipped {kind} search bar at {width}"));
                }
                if !terminal {
                    let query = win.find("search-query").bounds();
                    let replacement = win.find("search-replacement").bounds();
                    assert_eq!(query.left(), replacement.left());
                    assert!(query.bottom() <= replacement.top());
                }
                Ok(())
            })
            .map_err(|e| e.to_string())??;
        }
        cx.update_window(window, |_, win, _| win.resize(size(px(1400.), px(720.))))
            .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
    }
    Ok(())
}
