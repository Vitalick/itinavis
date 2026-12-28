//! Inspect one public key locally. A generic SSH exec channel cannot safely
//! manage a server's authorized keys or determine its authorization policy.
use super::*;
use gpui_kit::component::input::TextareaState;
use itinavis_ui_components::Textarea;
use ssh_key::{Algorithm, HashAlg, PublicKey};
use std::{io::Read, path::Path};
use zeroize::Zeroizing;

struct CheckedKey {
    line: String,
    fingerprint: String,
}

fn read_public_key(path: &Path) -> Result<CheckedKey, &'static str> {
    const INVALID: &str = "ssh.public_key.invalid";
    const UNREADABLE: &str = "ssh.public_key.unreadable";
    const MAX_BYTES: u64 = 256 * 1024;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pub"))
    {
        return Err(INVALID);
    }
    if !path.is_file() {
        return Err(UNREADABLE);
    }
    let file = std::fs::File::open(path).map_err(|_| UNREADABLE)?;
    if !file.metadata().map_err(|_| UNREADABLE)?.is_file() {
        return Err(UNREADABLE);
    }
    // Parse and fingerprint the same bounded input that the user can copy.
    // Never pass through a second line or authorized_keys options.
    let mut raw = Zeroizing::new(String::new());
    let length = file
        .take(MAX_BYTES + 1)
        .read_to_string(&mut raw)
        .map_err(|_| UNREADABLE)?;
    let line = raw.trim_end_matches(['\r', '\n']);
    if length as u64 > MAX_BYTES
        || line.contains(char::is_control)
        || line.contains(['\u{2028}', '\u{2029}'])
    {
        return Err(INVALID);
    }
    let key = PublicKey::from_openssh(line).map_err(|_| INVALID)?;
    if !matches!(
        key.algorithm(),
        Algorithm::Ed25519
            | Algorithm::Rsa { .. }
            | Algorithm::Ecdsa { .. }
            | Algorithm::SkEd25519
            | Algorithm::SkEcdsaSha2NistP256
    ) {
        return Err(INVALID);
    }
    Ok(CheckedKey {
        line: key.to_openssh().map_err(|_| INVALID)?,
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
    })
}

#[derive(Default)]
struct PublicKeyAssistant {
    loading: bool,
    selected: Option<(CheckedKey, Entity<TextareaState>)>,
    error: Option<&'static str>,
    copied: bool,
}

impl Workspace {
    pub(crate) fn public_key_assistant(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let assistant = cx.new(|_| PublicKeyAssistant::default());
        win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .width((win.viewport_size().width * 0.94).min(win.rem_size() * 39.))
                .title(label("ssh.public_key.title"))
                .child(assistant.clone())
        });
    }
}

impl PublicKeyAssistant {
    fn select_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("ssh.public_key.select").into()),
        });
        self.loading = true;
        cx.notify();
        cx.spawn_in(win, async move |owner, cx| {
            let result = match prompt.await {
                Ok(Ok(Some(files))) if files.len() == 1 => Some(
                    cx.background_spawn(async move { read_public_key(&files[0]) })
                        .await,
                ),
                Ok(Ok(None)) => None,
                _ => Some(Err("ssh.public_key.unreadable")),
            };
            let _ = owner.update_in(cx, |assistant, win, cx| {
                assistant.loading = false;
                if let Some(result) = result {
                    assistant.copied = false;
                    assistant.error = result.as_ref().err().copied();
                    assistant.selected = result.ok().map(|key| {
                        let text = cx.new(|cx| {
                            TextareaState::new(win, cx)
                                .soft_wrap(true)
                                .default_value(key.line.clone())
                        });
                        (key, text)
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for PublicKeyAssistant {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(label("ssh.public_key.hint"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("public-key-select")
                            .label(label("ssh.public_key.select"))
                            .disabled(self.loading)
                            .on_click(
                                cx.listener(|assistant, _, win, cx| assistant.select_file(win, cx)),
                            ),
                    )
                    .when(self.loading, |d| d.child(label("common.loading"))),
            )
            .when_some(self.error, |d, key| {
                d.child(
                    div()
                        .id("public-key-error")
                        .role(Role::Alert)
                        .test_support()
                        .text_color(cx.theme().danger)
                        .aria_label(label(key))
                        .child(label(key)),
                )
            })
            .when_some(self.selected.as_ref(), |d, (key, text)| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(label("ssh.access.fingerprint"))
                        .child(
                            div()
                                .id("public-key-fingerprint")
                                .test_support()
                                .aria_label(key.fingerprint.clone())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(key.fingerprint.clone()),
                        ),
                )
                .child(
                    Textarea::new(text)
                        .readonly(true)
                        .aria_label(label("ssh.public_key.key"))
                        .h(rems(5.)),
                )
                .child(label("ssh.public_key.install"))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .justify_end()
                    .when(self.selected.is_some(), |d| {
                        d.child(
                            Button::new("public-key-copy")
                                .disabled(self.loading)
                                .label(label(if self.copied {
                                    "ssh.public_key.copied"
                                } else {
                                    "ssh.public_key.copy"
                                }))
                                .on_click(cx.listener(|assistant, _, _, cx| {
                                    if let Some((key, _)) = &assistant.selected {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            key.line.clone(),
                                        ));
                                        assistant.copied = true;
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .child(
                        Button::new("public-key-close")
                            .label(label("ssh.access.close"))
                            .on_click(|_, win, cx| win.close_dialog(cx)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Algorithm, HashAlg, Workspace, read_public_key};
    use crate::{Arc, LocalFiles, Location};
    use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
    use ssh_key::{LineEnding, PrivateKey};
    use std::fs;

    #[test]
    fn public_key_assistant_rejects_private_keys_options_and_extra_lines() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("id.pub");
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let public = key.public_key().to_openssh().unwrap();
        let private = key.to_openssh(LineEnding::LF).unwrap();
        fs::write(&file, private.as_bytes()).unwrap();
        assert!(read_public_key(&file).is_err());
        for invalid in [
            format!("restrict {public}"),
            format!("{public}\n{public}"),
            format!("{public}\r{public}"),
            "ssh-ed25519 invalid".to_owned(),
            format!("{public} {}", "x".repeat(256 * 1024)),
        ] {
            fs::write(&file, invalid).unwrap();
            assert!(read_public_key(&file).is_err());
        }
        let wrong_extension = file.with_extension("");
        fs::write(&wrong_extension, public).unwrap();
        assert!(read_public_key(&wrong_extension).is_err());
    }

    #[gpui_kit::test]
    async fn public_key_assistant_copies_only_the_reviewed_key(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("id.pub");
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let line = format!("{} developer", key.public_key().to_openssh().unwrap());
        let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        fs::write(&path, format!("{line}\r\n")).unwrap();
        let base = Location {
            source: Arc::new(LocalFiles),
            path: folder.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                crate::bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::init_workspace(base, true, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(1100.), px(760.)));
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| w.public_key_assistant(win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        let choose = |cx: &mut TestAppContext, files| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click("public-key-select", cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert!(cx.did_prompt_for_paths());
            cx.simulate_path_prompt_response(|options| {
                assert!(options.files && !options.directories && !options.multiple);
                files
            });
            cx.run_until_parked();
        };
        choose(cx, Some(vec![path.clone()]));
        choose(cx, None);
        fs::write(&path, "invalid").unwrap();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                win.find("public-key-fingerprint").label(),
                Some(fingerprint.as_str())
            );
            win.click("public-key-copy", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|item| item.text()),
                Some(line)
            );
            assert!(workspace.read(cx).server_queue.is_empty());
        })
        .unwrap();
        choose(cx, Some(vec![path]));
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("public-key-error").visible());
            assert!(win.try_find("public-key-fingerprint").is_none());
            assert!(win.try_find("public-key-copy").is_none());
            win.click("public-key-close", cx);
            win.render_frame(cx);
            assert!(win.try_find("public-key-select").is_none());
        })
        .unwrap();
    }
}
