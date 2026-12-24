//! Pick a private key without reading it or starting authentication.
use super::*;
use gpui_kit::PathPromptOptions;

/// Keep the current credentials on cancellation. A closed owner cannot accept
/// a late response from the platform dialog.
pub(super) fn pick<T: 'static>(
    win: &mut Window,
    cx: &mut Context<T>,
    selected: impl FnOnce(&mut T, Result<PathBuf, &'static str>, &mut Window, &mut Context<T>) + 'static,
) {
    let prompt = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(label("ssh.credentials.pick_key").into()),
    });
    cx.spawn_in(win, async move |owner, cx| {
        let result = match prompt.await {
            Ok(Ok(None)) => return,
            Ok(Ok(Some(mut files))) => {
                let Some(path) = files.pop() else { return };
                validate(path)
            }
            _ => Err("ssh.credentials.pick_error"),
        };
        let _ = owner.update_in(cx, |owner, win, cx| selected(owner, result, win, cx));
    })
    .detach();
}

pub(crate) fn pick_for_input(input: &Entity<InputState>, win: &mut Window, cx: &mut App) {
    input.update(cx, |_, cx| {
        pick(win, cx, |field, result, win, cx| match result {
            Ok(path) => field.set_value(path.to_string_lossy().into_owned(), win, cx),
            Err(error) => {
                win.open_alert_dialog(cx, move |dialog, _, _| {
                    dialog
                        .title(label("ssh.credentials.pick_key"))
                        .description(label(error))
                });
            }
        });
    });
}

pub(super) fn validate(path: PathBuf) -> Result<PathBuf, &'static str> {
    // Both the editor and saved profiles use UTF-8. Never replace a character
    // with U+FFFD or silently trim a path to a different file.
    let value = path.to_str().ok_or("server.key_error")?;
    if value.trim() != value || value.is_empty() || value.contains(char::is_control) {
        return Err("server.key_error");
    }
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pub"))
    {
        return Err("ssh.credentials.public_key_file");
    }
    Ok(path)
}
