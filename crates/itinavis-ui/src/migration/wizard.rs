use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::scroll::ScrollableElement;
use itinavis_import::{Charset, Display, Profile, Reason};
use plan::Preview;
use std::collections::{BTreeSet, HashSet};
mod render;

#[cfg(all(windows, not(test)))]
fn suggested() -> String {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    for root in [CURRENT_USER, LOCAL_MACHINE] {
        if let Ok(value) = root
            .open(r"Software\Ghisler\Total Commander")
            .and_then(|k| k.get_string("IniFileName"))
            && !value.is_empty()
        {
            let path = reader::expand(&value);
            if path.is_file() {
                return path.display().to_string();
            }
        }
    }
    std::env::var_os("APPDATA")
        .map(|p| {
            PathBuf::from(p)
                .join(r"GHISLER\wincmd.ini")
                .display()
                .to_string()
        })
        .unwrap_or_default()
}
#[cfg(any(not(windows), test))]
fn suggested() -> String {
    String::new()
}

const ENCODINGS: [(&str, Charset); 6] = [
    ("Auto", Charset::Auto),
    ("UTF-8", Charset::Utf8),
    ("Windows-1251", Charset::Cyrillic),
    ("Windows-1252", Charset::Western),
    ("UTF-16 LE", Charset::Utf16LE),
    ("UTF-16 BE", Charset::Utf16BE),
];

struct Wizard {
    owner: WeakEntity<Workspace>,
    input: Entity<InputState>,
    base: Settings,
    original: Option<Vec<u8>>,
    groups: [PaneId; 2],
    fonts: HashSet<String>,
    replacement: Option<&'static str>,
    display: Display,
    encoding: usize,
    profile: Option<Profile>,
    selected: BTreeSet<String>,
    preview: Option<Preview>,
    error: Option<String>,
    busy: bool,
    revision: u64,
}

impl Workspace {
    pub(crate) fn import_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let original = match current() {
            Ok(raw) => raw,
            Err(e) => {
                self.settings_error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        let owner = cx.weak_entity();
        let size = win
            .display(cx)
            .map(|d| d.bounds().size)
            .unwrap_or_else(|| win.viewport_size());
        let scale = win.scale_factor();
        let display = Display {
            resolution: (
                (f32::from(size.width) * scale).round() as u32,
                (f32::from(size.height) * scale).round() as u32,
            ),
            dpi: (96. * scale).round() as u16,
        };
        let input = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder("wincmd.ini")
                .default_value(suggested())
        });
        let form = cx.new(|cx: &mut Context<Wizard>| {
            cx.subscribe(&input, |s, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    s.invalidate(cx);
                }
            })
            .detach();
            Wizard {
                owner,
                input,
                original,
                base: self.settings.clone(),
                groups: self.import_groups(),
                fonts: cx
                    .text_system()
                    .all_font_names()
                    .into_iter()
                    .map(|font| font.to_lowercase())
                    .collect(),
                display,
                encoding: 0,
                replacement: None,
                profile: None,
                selected: BTreeSet::new(),
                preview: None,
                error: None,
                busy: false,
                revision: 0,
            }
        });
        win.open_dialog(cx, move |d, win, cx| {
            let viewport = win.viewport_size();
            let rem = win.rem_size();
            d.centered()
                .overlay_closable(false)
                .width((viewport.width - rem * 2.).min(rem * 74.))
                .h((viewport.height - rem * 2.).min(rem * 50.))
                .title(label("import.settings"))
                .child(form.clone())
                .footer(form.update(cx, |w, cx| w.footer(cx)))
        });
    }
}
impl Wizard {
    fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.profile = None;
        self.replacement = None;
        self.busy = false;
        self.preview = None;
        self.error = None;
        cx.notify();
    }
    fn choose(&self, win: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("import.pick").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let picked = picker.await;
            let _ = owner.update_in(cx, |s, win, cx| match picked {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first() {
                        s.input
                            .update(cx, |i, cx| i.set_value(path.display().to_string(), win, cx));
                    }
                }
                Ok(Err(e)) => {
                    s.error = Some(e.to_string());
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }
    fn read(&mut self, cx: &mut Context<Self>) {
        let path = reader::expand(&self.input.read(cx).value());
        if path.as_os_str().is_empty() {
            return;
        }
        self.invalidate(cx);
        self.busy = true;
        let display = self.display;
        let encoding = ENCODINGS[self.encoding].1;
        let revision = self.revision;
        let job = cx.background_spawn(async move { reader::read(&path, encoding, display) });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |s, cx| {
                if revision != s.revision {
                    return;
                }
                s.busy = false;
                match result {
                    Ok(profile) => {
                        s.selected = profile.settings.iter().map(|c| c.section.clone()).collect();
                        s.profile = Some(profile);
                        s.rebuild(cx);
                    }
                    Err(e) => {
                        s.error = Some(e.to_string());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        self.preview = self.profile.as_ref().map(|p| {
            Preview::build(
                &self.base,
                p,
                &self.selected,
                self.groups,
                &self.fonts,
                self.replacement,
            )
        });
        cx.notify();
    }
    fn apply(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = &self.preview else {
            return;
        };
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let live = &owner.read(cx).settings;
        let result = if serde_json::to_value(live).ok() != serde_json::to_value(&self.base).ok() {
            Err(io::Error::other(label("import.stale")))
        } else {
            publish(live, &self.original, preview.draft.clone())
        };
        match result {
            Ok(settings) => {
                owner.update(cx, |w, cx| {
                    if let Some(next) = settings {
                        w.install_import(next, cx);
                    }
                    w.notice = Some(label("import.done"));
                    cx.notify();
                });
                win.close_dialog(cx);
            }
            Err(e) => {
                self.error = Some(format!("{} · {e}", label("settings.error")));
                cx.notify();
            }
        }
    }
    fn footer(&self, cx: &Context<Self>) -> Div {
        let any = self.base.imported.tabs.iter().any(|v| !v.is_empty());
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .pt_2()
            .gap_2()
            .justify_end()
            .when(any, |d| {
                d.child(
                    Button::new("import-open-tabs")
                        .label(label("import.open_tabs"))
                        .on_click(cx.listener(|s, _, win, cx| {
                            win.close_dialog(cx);
                            let _ = s.owner.update(cx, |w, cx| w.open_imported(win, cx));
                        })),
                )
            })
            .child(
                Button::new("import-cancel")
                    .label(label("common.cancel"))
                    .on_click(|_, win, cx| win.close_dialog(cx)),
            )
            .child(
                Button::new("import-apply")
                    .primary()
                    .label(label("common.apply"))
                    .disabled(self.preview.as_ref().is_none_or(|p| p.changes.is_empty()))
                    .on_click(cx.listener(|s, _, win, cx| s.apply(win, cx))),
            )
    }
}
