use crate::{Workspace, settings::Appearance};
use gpui_kit::{
    AnyWindowHandle, AppContext, AsyncApp, Entity, SharedString, Window, px, size,
    test::TestWindowExt,
};
use itinavis::label;
use std::{path::Path, time::Duration};

#[test]
#[ignore = "Run alone on a desktop or Xvfb with a programming font and a plain monospace font"]
fn terminal_fonts_en() {
    run("en");
}

#[test]
#[ignore = "Run alone on a desktop or Xvfb with a programming font and a plain monospace font"]
fn terminal_fonts_ru() {
    run("ru");
}

#[cfg(windows)]
fn run(language: &'static str) {
    super::workspace_snapshots(super::Sample::Fonts(language));
}

#[cfg(target_os = "linux")]
fn run(language: &'static str) {
    use crate::{Settings, bind_keys, icons};
    use gpui_kit::{Bounds, WindowBounds, WindowOptions, application, point};
    use itinavis_files::{LocalFiles, Location};
    use std::sync::{Arc, mpsc};

    // The X11 backend has no render_to_image. Exercise the same native
    // window, fonts and controls without saving the Windows guide images.
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().to_owned();
    let (send, receive) = mpsc::channel();
    application().with_assets(icons::Icons).run(move |cx| {
        gpui_kit::init(cx);
        icons::init(cx);
        bind_keys(cx);
        cx.set_reduce_motion(true);
        let mut settings = Settings::read();
        settings.language = language;
        settings.configured = true;
        settings.restore_layout = false;
        settings.save().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path,
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1400.), px(1000.)),
            ))),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, move |win, cx| {
            cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
        });
        cx.spawn(async move |cx| {
            let (window, workspace) = opened.await.unwrap();
            let result = check(cx, window, &workspace, None, language).await;
            let _ = send.send(result);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    receive
        .try_recv()
        .expect("renderer exited unexpectedly")
        .unwrap();
}

async fn settle(cx: &mut AsyncApp, window: AnyWindowHandle) -> Result<(), String> {
    // Let the list finish its search and the platform process resizes.
    cx.background_executor()
        .timer(Duration::from_millis(160))
        .await;
    cx.update_window(window, |_, win, cx| win.render_frame(cx))
        .map_err(|e| e.to_string())
}

const LIGATURES: &str = "editor.appearance.ligatures";

async fn check_font_selection(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    picker: &'static str,
    plain: &str,
    code: &str,
) -> Result<(), String> {
    for (name, supported) in [(plain, false), (code, true)] {
        cx.update_window(window, |_, win, cx| win.click(picker, cx))
            .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| win.input(name, cx))
            .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            win.click(SharedString::from(format!("font-sample-{name}")), cx);
        })
        .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            assert_eq!(win.find(picker).value(), Some(name));
            let checkbox = win.find(LIGATURES);
            assert_eq!(
                checkbox.disabled() == Some(true),
                !supported,
                "{picker}: {name}"
            );
            assert_eq!(
                checkbox.checked(),
                Some(supported && picker != "design-family")
            );
            if !supported || picker == "design-family" {
                win.click(LIGATURES, cx);
                win.render_frame(cx);
                assert_eq!(win.find(LIGATURES).checked(), Some(supported));
                assert_eq!(win.find(picker).value(), Some(name));
            }
            eprintln!("{picker}: {name}, ligatures available: {supported}");
        })
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// Compare the actual rendered controls. A font engine test alone can pass
// even if a widget discards the features or reuses the previous layout.
fn check_operators(
    win: &mut Window,
    cx: &mut gpui_kit::App,
    output: Option<&Path>,
    id: &'static str,
    name: &str,
) -> Result<(), String> {
    use image::GenericImageView;
    let Some(output) = output else { return Ok(()) };
    let capture = |win: &mut Window| {
        let bounds = win.find(id).bounds();
        let edge = |v: gpui_kit::Pixels| (f32::from(v) * win.scale_factor()).round() as u32;
        let image = win.render_to_image().map_err(|e| e.to_string())?;
        let width = if id == "ligature-sample" {
            bounds.size.width
        } else {
            bounds.size.width.min(px(300.))
        };
        Ok::<_, String>(
            image
                .view(
                    edge(bounds.left()),
                    edge(bounds.top()),
                    edge(width),
                    edge(bounds.size.height),
                )
                .to_image(),
        )
    };
    let key = LIGATURES;
    assert_eq!(win.find(key).checked(), Some(true));
    let enabled = capture(win)?;
    win.click(key, cx);
    win.render_frame(cx);
    win.render_frame(cx);
    let disabled = capture(win)?;
    for (state, image) in [("on", &enabled), ("off", &disabled)] {
        image
            .save(output.join(format!("operators-{name}-{state}.png")))
            .map_err(|e| e.to_string())?;
    }
    win.click(key, cx);
    win.render_frame(cx);
    win.render_frame(cx);
    if enabled == disabled {
        return Err(format!(
            "{name}: toggling ligatures left the rendered pixels unchanged"
        ));
    }
    Ok(())
}

pub(super) async fn check(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    workspace: &Entity<Workspace>,
    output: Option<&Path>,
    language: &str,
) -> Result<(), String> {
    let installed = cx
        .update_window(window, |_, win, cx| {
            crate::terminal::Appearance::installed(win, cx)
        })
        .map_err(|e| e.to_string())?;
    let family = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| installed.iter().find(|f| f == name))
            .ok_or_else(|| {
                format!("Install one of {names:?} to run the font checks. Found {installed:?}")
            })
    };
    let code = family(&["Cascadia Code", "Fira Code"])?;
    let plain = family(&["Consolas", "DejaVu Sans Mono", "Liberation Mono"])?;
    cx.update_window(window, |_, win, _| {
        crate::terminal::Appearance::check_ligatures(win, code)
    })
    .map_err(|e| e.to_string())?;
    let sample = |i: usize| SharedString::from(format!("font-sample-{}", installed[i]));
    let chosen = installed.iter().find(|f| f.as_str() != "Consolas").unwrap();
    for (mode, suffix) in [(Appearance::Light, ""), (Appearance::Dark, "-dark")] {
        let save = |win: &mut Window, name: &str| {
            let Some(output) = output else { return Ok(()) };
            win.render_to_image()
                .map_err(|e| e.to_string())?
                .save(output.join(format!("{name}{suffix}-{language}.png")))
                .map_err(|e| e.to_string())
        };
        cx.update_window(window, |_, win, cx| {
            mode.apply(win, cx);
            workspace.update(cx, |w, cx| w.preferences(win, cx));
        })
        .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            win.click("editor.appearance.title", cx);
            win.render_frame(cx);
        })
        .map_err(|e| e.to_string())?;
        check_font_selection(cx, window, "editor-font", plain, code).await?;
        cx.update_window(window, |_, win, cx| {
            save(win, "editor-appearance")?;
            if suffix.is_empty() {
                check_operators(win, cx, output, "ligature-sample", "editor-font")?;
                check_operators(win, cx, output, "editor-code-sample", "editor")?;
            }
            win.click("settings.sections.files", cx);
            win.render_frame(cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        check_font_selection(cx, window, "viewer-font", plain, code).await?;
        cx.update_window(window, |_, win, cx| {
            save(win, "viewer-font")?;
            if suffix.is_empty() {
                check_operators(win, cx, output, "ligature-sample", "viewer-font")?;
            }
            win.click("settings.sections.terminal", cx);
            win.render_frame(cx);
            save(win, "terminal-profiles")?;
            win.click("terminal.encoding.title", cx);
            win.render_frame(cx);
            save(win, "terminal-encodings")?;
            win.click("terminal.design.title", cx);
            win.click("terminal.design.font", cx);
            win.render_frame(cx);
            win.click("terminal.font_size.title", cx);
            win.press("secondary-a", cx);
            win.input("16", cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
        check_font_selection(cx, window, "design-family", plain, code).await?;
        cx.update_window(window, |_, win, cx| {
            if suffix.is_empty() {
                check_operators(win, cx, output, "terminal-code-sample", "terminal")?;
                check_operators(win, cx, output, "ligature-sample", "terminal-font")?;
            }
            win.click("terminal.design.italic", cx);
            win.render_frame(cx);
            save(win, "font")?;
            win.click(LIGATURES, cx);
            win.render_frame(cx);
            assert_eq!(win.find("design-family").value(), Some(code.as_str()));
            win.click("design-family", cx);
            win.render_frame(cx);
            win.click("system-font-sample", cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            win.click("design-family", cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            save(win, "font-picker")?;
            let a = win.try_find(sample(0)).ok_or_else(|| {
                format!("No first sample, picker {:?}", win.find("design-family"))
            })?;
            let b = win.try_find(sample(1)).ok_or_else(|| {
                format!("No second sample, picker {:?}", win.find("design-family"))
            })?;
            assert!(a.visible() && b.visible());
            assert_eq!(a.bounds().left(), b.bounds().left());
            win.input("zzz-no-such-font", cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            assert!(win.find("design-font-empty").visible());
            if win.try_find("clean").is_some() {
                win.click("clean", cx);
            } else {
                win.press("secondary-a", cx);
                win.press("backspace", cx);
            }
        })
        .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            if !win.try_find(sample(0)).is_some_and(|s| s.visible()) {
                save(win, "font-cleared")?;
                return Err("Clearing the filter did not reveal the first sample".to_string());
            }
            win.press("escape", cx);
            Ok(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            assert_eq!(
                win.find("design-family").value(),
                Some(label("terminal.options.default").as_str())
            );
            win.click("design-family", cx);
        })
        .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| win.input(chosen, cx))
            .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            let id = SharedString::from(format!("font-sample-{chosen}"));
            if !win.try_find(id.clone()).is_some_and(|s| s.visible()) {
                save(win, "font-filtered")?;
                return Err(format!("Family {chosen} missing after search"));
            }
            win.click(id, cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            assert_eq!(win.find("design-family").value(), Some(chosen.as_str()));
            win.click("terminal.design.underline", cx);
            win.click("terminal.design.strike", cx);
            win.render_frame(cx);
            for id in [
                "terminal.design.italic",
                "terminal.design.underline",
                "terminal.design.strike",
            ] {
                assert_eq!(win.find(id).checked(), Some(true));
            }
            save(win, "font-preview")?;
            win.click("cancel", cx);
            win.render_frame(cx);
            assert_eq!(workspace.read(cx).settings.terminal_font, None);
            win.resize(size(px(800.), px(640.)));
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| w.preferences(win, cx));
            win.render_frame(cx);
            win.click("settings.sections.terminal", cx);
            win.click("settings-search", cx);
            win.input(&label("terminal.design.font"), cx);
        })
        .map_err(|e| e.to_string())?;
        settle(cx, window).await?;
        cx.update_window(window, |_, win, cx| {
            for filtered in [true, false] {
                win.render_frame(cx);
                assert!(win.find("settings.sections.workspace").visible());
                assert_eq!(win.find("settings.sections.terminal").checked(), Some(true));
                assert_eq!(
                    win.find("design-family").value(),
                    Some(label("terminal.options.default").as_str())
                );
                assert_eq!(win.find("terminal.design.italic").checked(), Some(false));
                assert!(win.find("terminal.design.strike").visible());
                if filtered {
                    win.within("settings-search").click("clean", cx);
                }
            }
            save(win, "font-narrow")?;
            win.click("cancel", cx);
            win.resize(size(px(1400.), px(1000.)));
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        settle(cx, window).await?;
    }
    Ok(())
}
