use super::*;
use gpui_kit::{AnyWindowHandle, AsyncApp};
use image::GenericImageView;

#[test]
#[ignore = "Run alone on Windows with D3D11 and the transfers plugin"]
fn delete_en() {
    workspace_snapshots(Sample::Delete("en"));
}

#[test]
#[ignore = "Run alone on Windows with D3D11 and the transfers plugin"]
fn delete_ru() {
    workspace_snapshots(Sample::Delete("ru"));
}

// Display a local review without giving the example any filesystem access.
struct DeleteExample;

impl FileSource for DeleteExample {
    fn can_recycle(&self) -> bool {
        true
    }

    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }

    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        Ok(vec![Entry::posix(
            path.join("Example.txt"),
            Kind::File,
            Some(360),
        )])
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub(super) fn folder() -> Location {
    Location {
        source: Arc::new(DeleteExample),
        path: r"C:\Examples".into(),
    }
}

pub(super) async fn check(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    output: &Path,
    language: &str,
) -> Result<(), String> {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("down", cx);
        win.press("shift-delete", cx);
    })
    .map_err(|e| e.to_string())?;
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        let ready = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.try_find("transfer.delete.permanent")
                    .is_some_and(|c| c.checked() == Some(true))
                    && win
                        .try_find("ok")
                        .is_some_and(|b| b.focused() == Some(true))
            })
            .map_err(|e| e.to_string())?;
        if ready {
            break;
        }
    }
    cx.background_executor()
        .timer(Duration::from_millis(260))
        .await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("transfer.delete.permanent").checked(), Some(true));
        assert_eq!(
            win.find("transfer.delete.skip_confirmation").checked(),
            Some(false)
        );
        assert!(win.try_find("tx-retry-scan").is_none());
        assert_eq!(win.find("ok").focused(), Some(true));
        let bounds = win.within("dialog").find("surface").bounds();
        let edge = |v: gpui_kit::Pixels| (f32::from(v) * win.scale_factor()).round() as u32;
        win.render_to_image()
            .map_err(|e| e.to_string())?
            .view(
                edge(bounds.left()),
                edge(bounds.top()),
                edge(bounds.size.width),
                edge(bounds.size.height),
            )
            .to_image()
            .save(output.join(format!("delete-{language}.png")))
            .map_err(|e| e.to_string())
    })
    .map_err(|e| e.to_string())?
}
