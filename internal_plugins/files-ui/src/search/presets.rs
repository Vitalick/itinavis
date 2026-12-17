//! Named criteria belong to the current Itinavis profile. Loading a preset
//! edits the form and does not start a search or open another connection.
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

type Saved = BTreeMap<String, Criteria>;

pub(super) struct Presets {
    pub(super) name: Entity<InputState>,
    saved: Saved,
    pending: Option<Change>,
    busy: bool,
    error: Option<String>,
}

struct Change {
    name: String,
    old: Option<Criteria>,
    new: Option<Criteria>,
}

fn persist(path: &Path, change: Option<Change>) -> io::Result<Saved> {
    // Different search windows may still show older versions of the same list.
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut saved: Saved = itinavis_config::read_json(path)?;
    if let Some(change) = change {
        if saved.get(&change.name) != change.old.as_ref() {
            return Err(io::Error::other(label("search.preset.conflict")));
        }
        if let Some(data) = change.new {
            saved.insert(change.name, data);
        } else {
            saved.remove(&change.name);
        }
        itinavis_config::write_json(path, &saved)?;
    }
    Ok(saved)
}

impl Presets {
    pub(super) fn new(win: &mut Window, cx: &mut Context<Search>) -> Self {
        let name = cx.new(|cx| InputState::new(win, cx).placeholder(label("search.preset.name")));
        let mut presets = Self {
            name,
            saved: Saved::new(),
            pending: None,
            busy: false,
            error: None,
        };
        presets.sync(None, cx);
        presets
    }

    fn sync(&mut self, change: Option<Change>, cx: &mut Context<Search>) {
        self.busy = true;
        self.pending = None;
        self.error = None;
        let job = cx.background_spawn(async move {
            let path = itinavis_config::config_file("search-presets.json")?;
            persist(&path, change)
        });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |s, cx| {
                s.presets.busy = false;
                match result {
                    Ok(saved) => s.presets.saved = saved,
                    Err(e) => {
                        s.presets.error = Some(format!("{} · {e}", label("search.preset.error")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn change(&mut self, name: String, new: Option<Criteria>, cx: &mut Context<Search>) {
        if self.busy {
            return;
        }
        self.error = None;
        let old = self.saved.get(&name).cloned();
        let change = Change { name, old, new };
        if change.old.is_some() {
            self.pending = Some(change);
        } else {
            self.sync(Some(change), cx);
        }
        cx.notify();
    }
}

impl Search {
    pub(super) fn save_preset(&mut self, cx: &mut Context<Self>) {
        let name = self.presets.name.read(cx).value();
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            self.presets.error = Some(label("search.preset.invalid"));
            cx.notify();
            return;
        }
        let criteria = self.criteria_snapshot(cx);
        self.presets.change(name.into(), Some(criteria), cx);
    }

    pub(super) fn presets(&self, cx: &Context<Self>) -> Div {
        let p = &self.presets;
        let disabled = p.busy || p.pending.is_some();
        let row = || div().flex().gap_1().items_center().min_w_0();
        crate::form_section(label("search.preset.name"), cx)
            .gap_2()
            .child(
                row()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&p.name)
                                .id("search-preset-name")
                                .small()
                                .disabled(disabled)
                                .aria_label(label("search.preset.name")),
                        ),
                    )
                    .child(
                        Button::new("search-preset-save")
                            .small()
                            .disabled(disabled)
                            .label(label("search.preset.save"))
                            .on_click(cx.listener(|s, _, _, cx| s.save_preset(cx))),
                    )
                    .child(
                        Button::new("search-preset-refresh")
                            .small()
                            .ghost()
                            .disabled(disabled)
                            .icon(assets::IconName::RefreshCw)
                            .tooltip(label("common.refresh"))
                            .accessibility_label(label("common.refresh"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.presets.sync(None, cx);
                                cx.notify();
                            })),
                    ),
            )
            .when_some(p.pending.as_ref(), |d, change| {
                let key = if change.new.is_some() {
                    "search.preset.replace"
                } else {
                    "search.preset.remove"
                };
                d.child(
                    row()
                        .child(div().flex_1().min_w_0().truncate().child(format!(
                            "{} «{}»?",
                            label(key),
                            change.name
                        )))
                        .child(
                            Button::new("search-preset-ok")
                                .small()
                                .label(label("common.ok"))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    let change = s.presets.pending.take();
                                    s.presets.sync(change, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("search-preset-cancel")
                                .small()
                                .label(label("common.cancel"))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.presets.pending = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when_some(p.error.clone(), |d, text| {
                d.child(div().text_xs().text_color(cx.theme().danger).child(text))
            })
            .child(
                crate::form_section(label("search.presets"), cx)
                    .min_h_24()
                    .pr_3()
                    .overflow_y_scrollbar()
                    .when(p.saved.is_empty() && p.error.is_none(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(label(if p.busy {
                                    "status.loading"
                                } else {
                                    "search.preset.empty"
                                })),
                        )
                    })
                    .children(p.saved.keys().enumerate().map(|(i, name)| {
                        let load = name.clone();
                        let remove = name.clone();
                        row()
                            .flex_shrink_0()
                            .child(div().min_w_0().flex_1().truncate().child(name.clone()))
                            .child(
                                Button::new(("search-preset-load", i))
                                    .small()
                                    .disabled(disabled)
                                    .label(label("search.preset.load"))
                                    .on_click(cx.listener(move |s, _, win, cx| {
                                        if let Some(data) = s.presets.saved.get(&load).cloned() {
                                            s.presets.name.update(cx, |f, cx| {
                                                f.set_value(load.clone(), win, cx)
                                            });
                                            s.apply_criteria(data, win, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new(("search-preset-delete", i))
                                    .small()
                                    .ghost()
                                    .disabled(disabled)
                                    .icon(assets::IconName::Trash)
                                    .accessibility_label(format!(
                                        "{} {name}",
                                        label("search.preset.remove")
                                    ))
                                    .tooltip(label("search.preset.remove"))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.presets.change(remove.clone(), None, cx)
                                    })),
                            )
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Criteria, persist};

    #[test]
    fn search_presets_roundtrip_preserves_other_windows_and_rejects_stale_removal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("search-presets.json");
        let mut data = Criteria::default();
        data.fields.insert("search_mask".into(), "*.xml".into());
        data.rules.archives = true;
        let insert = |name: &str| Change {
            name: name.into(),
            old: None,
            new: Some(data.clone()),
        };
        assert!(persist(&path, None).unwrap().is_empty());
        persist(&path, Some(insert("Отчёты"))).unwrap();
        persist(&path, Some(insert("Документы"))).unwrap();
        let saved = persist(&path, None).unwrap();
        assert_eq!(saved["Отчёты"], data);
        assert!(persist(&path, Some(insert("Отчёты"))).is_err());
        let change = |old, new| Change {
            name: "Отчёты".into(),
            old,
            new,
        };
        persist(
            &path,
            Some(change(Some(data.clone()), Some(Criteria::default()))),
        )
        .unwrap();
        assert!(persist(&path, Some(change(Some(data), None))).is_err());
        let result = persist(&path, Some(change(Some(Criteria::default()), None))).unwrap();
        assert_eq!(result.len(), 1);
        assert!(result.contains_key("Документы"));

        std::fs::write(&path, "{").unwrap();
        assert!(persist(&path, Some(change(None, Some(Criteria::default())))).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
    }
}
