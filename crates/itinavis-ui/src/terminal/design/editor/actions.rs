use super::{Design, Editor, Scope, clipboard, label};
use gpui_kit::{
    AppContext, Context, PathPromptOptions, Window,
    component::menu::{PopupMenu, PopupMenuItem},
};
use std::{io::Read, path::Path};

fn import(path: &Path) -> Option<Design> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 65536 {
        return None;
    }
    let design: Design = serde_json::from_slice(&bytes).ok()?;
    (design.style.valid()
        && design.family.as_deref().is_none_or(|name| {
            !name.is_empty() && name.chars().count() <= 128 && !name.contains(char::is_control)
        }))
    .then_some(design)
}

impl Editor {
    pub(super) fn actions(
        &self,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let owner = cx.weak_entity();
        let style = self.current.style.options.copy_style;
        move |menu, _, _| {
            let item = |key: &str, action: fn(&mut Editor, &mut Window, &mut Context<Editor>)| {
                let owner = owner.clone();
                PopupMenuItem::new(label(key)).on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |e, cx| action(e, win, cx));
                })
            };
            menu.item(item("terminal.design.duplicate", Self::save_as))
                .item(item("terminal.design.builtins", Self::restore_profiles))
                .separator()
                .item(
                    item("terminal.design.copy_style", |e, _, cx| {
                        e.current.style.options.copy_style = !e.current.style.options.copy_style;
                        cx.notify();
                    })
                    .checked(style)
                    .disabled(!clipboard::supported()),
                )
                .separator()
                .item(item("terminal.design.import", Self::import))
                .item(item("terminal.design.export", Self::export))
        }
    }

    fn import(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("terminal.design.import").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(mut paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.pop() else {
                return;
            };
            let design = cx.background_spawn(async move { import(&path) }).await;
            let _ = owner.update_in(cx, |e, win, cx| {
                if let Some(d) = design {
                    e.select(None, d, win, cx);
                    e.save_as(win, cx);
                } else {
                    e.error = Some("terminal.design.import_error");
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn export(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let design = self.current.clone();
        let dir = std::env::home_dir().unwrap_or_default();
        let picker = cx.prompt_for_new_path(&dir, Some("itinavis-terminal.json"));
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(path))) = picker.await else {
                return;
            };
            let result = cx
                .background_spawn(async move { itinavis_config::write_json(&path, &design) })
                .await;
            let _ = owner.update(cx, |e, cx| {
                e.error = result.err().map(|_| "terminal.design.export_error");
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn make_default(
        &mut self,
        _: &gpui_kit::ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remember = true;
        if self.scope == Scope::Settings {
            self.applied(cx);
            return;
        }
        if self.scope == Scope::Application {
            self.initial = self.current.clone();
        }
        cx.notify();
        win.dispatch_action(
            Box::new(gpui_kit::component::dialog::Confirm { secondary: false }),
            cx,
        );
    }
}

#[test]
fn export_import_checks_appearance_and_never_treats_terminal_input_as_a_profile() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let mut profile = Design::application(&crate::Settings::default());
    profile.style.options.text.cursor = Some(0x12561a);
    itinavis_config::write_json(&path, &profile).unwrap();
    assert_eq!(import(&path), Some(profile.clone()));
    profile.style.options.line_spacing = 0;
    itinavis_config::write_json(&path, &profile).unwrap();
    assert!(import(&path).is_none());
}
