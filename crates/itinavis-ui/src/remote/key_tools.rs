//! Each tool asks for a destination explicitly. Passwords and key contents
//! never enter the catalog or the recent paths list.
use super::*;
use gpui_kit::PathPromptOptions;
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_ssh::{KeyFile, KeyType};
use itinavis_ui_components::DropdownMenu;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyTool {
    Create,
    Convert,
    Certificate,
}

fn algorithm_label(kind: KeyType) -> &'static str {
    match kind {
        KeyType::Ed25519 => "Ed25519",
        KeyType::EcdsaP256 => "ECDSA (P-256)",
        KeyType::Rsa4096 => "RSA (4096)",
    }
}

struct KeyDialog {
    algorithm: KeyType,
    tool: KeyTool,
    source: Option<PathBuf>,
    old: Entity<InputState>,
    new: Entity<InputState>,
    repeat: Entity<InputState>,
    busy: bool,
    error: Option<&'static str>,
    saved: Option<(PathBuf, String)>,
}

impl Workspace {
    pub(crate) fn key_tool(&self, tool: KeyTool, win: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| {
            let mut field = || cx.new(|cx| InputState::new(win, cx).masked(true));
            KeyDialog {
                algorithm: KeyType::Ed25519,
                tool,
                source: None,
                old: field(),
                new: field(),
                repeat: field(),
                busy: false,
                error: None,
                saved: None,
            }
        });
        let title = match tool {
            KeyTool::Create => "key_tools.create",
            KeyTool::Convert => "key_tools.convert",
            KeyTool::Certificate => "key_tools.certificate",
        };
        win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .title(label(title))
                .width((win.viewport_size().width * 0.94).min(win.rem_size() * 38.))
                .overlay_closable(false)
                .on_cancel({
                    let view = view.clone();
                    move |_, _, cx| !view.read(cx).busy
                })
                .child(view.clone())
        });
    }
}

impl KeyDialog {
    fn select_source(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label(self.source_label()).into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = prompt.await;
            let _ = owner.update_in(cx, |v, win, cx| {
                match result {
                    Ok(Ok(Some(mut paths))) => {
                        v.source = paths.pop();
                        v.error = None;
                        v.old.update(cx, |f, cx| f.set_value("", win, cx));
                    }
                    Ok(Ok(None)) => return,
                    _ => v.error = Some("key_tools.error"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn source_label(&self) -> &'static str {
        if self.tool == KeyTool::Convert {
            "key_tools.choose_key"
        } else {
            "key_tools.choose_certificate"
        }
    }

    fn save(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.saved.is_some() {
            return;
        }
        let (op, name) = match (self.tool, self.source.clone()) {
            (KeyTool::Create, _) => (
                KeyFile::Create(self.algorithm),
                match self.algorithm {
                    KeyType::Ed25519 => "id_ed25519",
                    KeyType::EcdsaP256 => "id_ecdsa",
                    KeyType::Rsa4096 => "id_rsa",
                },
            ),
            (KeyTool::Convert, Some(path)) => (KeyFile::Convert(path), "id_openssh"),
            (KeyTool::Certificate, Some(path)) => (KeyFile::Certificate(path), "public.pub"),
            _ => return,
        };
        let old = Zeroizing::new(self.old.read(cx).value().to_string());
        let new = Zeroizing::new(self.new.read(cx).value().to_string());
        let cert = self.tool == KeyTool::Certificate;
        if !cert && (new.is_empty() || self.repeat.read(cx).value().as_ref() != new.as_str()) {
            self.error = Some("key_tools.invalid");
            cx.notify();
            return;
        }
        let dir = self
            .source
            .as_ref()
            .and_then(|p| p.parent().map(PathBuf::from))
            .or_else(std::env::home_dir)
            .unwrap_or_default();
        let picker = cx.prompt_for_new_path(&dir, Some(name));
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(win, async move |owner, cx| {
            let result = match picker.await {
                Ok(Ok(Some(path))) if owner.upgrade().is_some() => Some(
                    cx.background_spawn(async move {
                        itinavis_ssh::write_key_file(op, &path, &old, &new)
                            .map(|fp| (path, fp))
                            .map_err(|error| match error {
                                ConnectError::Io(e)
                                    if e.kind() == std::io::ErrorKind::AlreadyExists =>
                                {
                                    "key_tools.collision"
                                }
                                ConnectError::UnlockKey | ConnectError::KeyUnavailable if cert => {
                                    "key_tools.invalid_cert"
                                }
                                ConnectError::UnlockKey | ConnectError::KeyUnavailable => {
                                    "key_tools.invalid_source"
                                }
                                _ => "key_tools.error",
                            })
                    })
                    .await,
                ),
                Ok(Err(_)) => Some(Err("key_tools.error")),
                _ => None,
            };
            let _ = owner.update_in(cx, |v, win, cx| {
                v.busy = false;
                match result {
                    Some(Ok(saved)) => {
                        for field in [&v.old, &v.new, &v.repeat] {
                            field.update(cx, |f, cx| f.set_value("", win, cx));
                        }
                        v.saved = Some(saved);
                    }
                    Some(Err(error)) => v.error = Some(error),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for KeyDialog {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = |key: &'static str, input: &Entity<InputState>| {
            div().flex().flex_col().gap_1().child(label(key)).child(
                Input::new(input)
                    .id(key)
                    .aria_label(label(key))
                    .disabled(self.busy),
            )
        };
        let tool = self.tool;
        let done = self.saved.is_some();
        let ready = tool == KeyTool::Create || self.source.is_some();
        let form = div().flex().flex_col().gap_2().text_sm();
        let form = if let Some((path, fp)) = &self.saved {
            form.child(path.display().to_string())
                .child(label("key_tools.saved"))
                .child(fp.clone())
        } else {
            form.when(tool == KeyTool::Create, |d| {
                let owner = cx.weak_entity();
                let current = self.algorithm;
                d.child(
                    div()
                        .flex()
                        .gap_3()
                        .items_center()
                        .child(label("key_tools.algorithm"))
                        .child(
                            Button::new("key-file-type")
                                .label(algorithm_label(current))
                                .dropdown_caret(true)
                                .disabled(self.busy)
                                .dropdown_menu(move |mut menu, _, _| {
                                    for kind in
                                        [KeyType::Ed25519, KeyType::EcdsaP256, KeyType::Rsa4096]
                                    {
                                        let owner = owner.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(algorithm_label(kind))
                                                .checked(kind == current)
                                                .on_click(move |_, _, cx| {
                                                    let _ = owner.update(cx, |dialog, cx| {
                                                        dialog.algorithm = kind;
                                                        cx.notify();
                                                    });
                                                }),
                                        );
                                    }
                                    menu
                                }),
                        ),
                )
            })
            .child(label(if tool == KeyTool::Certificate {
                "key_tools.certificate_hint"
            } else {
                "key_tools.pair"
            }))
            .when(tool != KeyTool::Create, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("key-file-pick")
                                .icon(assets::IconName::FolderOpen)
                                .label(label(self.source_label()))
                                .disabled(self.busy)
                                .on_click(cx.listener(|v, _, win, cx| v.select_source(win, cx))),
                        )
                        .when_some(self.source.as_ref(), |d, path| {
                            d.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(path.display().to_string()),
                            )
                        }),
                )
            })
            .when(tool == KeyTool::Convert, |d| {
                d.child(field("key_tools.old", &self.old))
            })
            .when(tool != KeyTool::Certificate, |d| {
                d.child(field("key_tools.new", &self.new))
                    .child(field("key_tools.repeat", &self.repeat))
            })
            .when_some(self.error, |d, key| {
                d.child(
                    div()
                        .id("key-file-error")
                        .role(Role::Alert)
                        .test_support()
                        .aria_label(label(key))
                        .text_color(cx.theme().danger)
                        .child(label(key)),
                )
            })
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("key-file-fields")
                    .max_h(win.viewport_size().height * 0.62)
                    .overflow_y_scroll()
                    .child(form),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .when(self.busy, |d| d.child(label("common.loading")))
                    .child(
                        Button::new("key-file-cancel")
                            .label(label(if done {
                                "ssh.access.close"
                            } else {
                                "common.cancel"
                            }))
                            .disabled(self.busy)
                            .on_click(|_, win, cx| win.close_dialog(cx)),
                    )
                    .when(!done, |d| {
                        d.child(
                            Button::new("key-file-save")
                                .primary()
                                .label(label("key_tools.select"))
                                .disabled(self.busy || !ready)
                                .on_click(cx.listener(|v, _, win, cx| v.save(win, cx))),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::Workspace;
    use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
    use itinavis_files::{LocalFiles, Location};
    use std::sync::Arc;

    #[gpui_kit::test]
    async fn key_file_dialog_validates_before_choosing_and_writes_an_encrypted_pair(
        cx: &mut TestAppContext,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                crate::bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(folder, win, cx))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(1050.), px(860.)));
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.perform(crate::menus::Item::CreateSshKey, win, cx)
            });
            win.render_frame(cx);
            win.click("key-file-save", cx);
            win.render_frame(cx);
            assert!(win.find("key-file-error").visible());
            for field in ["key_tools.new", "key_tools.repeat"] {
                win.click(field, cx);
                win.input("test value", cx);
            }
            win.click("key-file-save", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let target = temp.path().join("test_id");
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        cx.run_until_parked();
        assert!(
            std::fs::read_to_string(&target)
                .unwrap()
                .starts_with("-----BEGIN OPENSSH PRIVATE KEY-----")
        );
        assert!(
            std::fs::read_to_string(temp.path().join("test_id.pub"))
                .unwrap()
                .starts_with("ssh-ed25519 ")
        );
    }
}
