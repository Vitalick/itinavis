//! Command library. The side panel edits a draft and never sends it.
use super::*;
use gpui_kit::component::{Selectable as _, input::Textarea, scroll::ScrollableElement};
mod store;
use store::Entries;

pub(crate) struct Library {
    owner: WeakEntity<Workspace>,
    path: Option<PathBuf>,
    saved: Entries,
    imported: Entries,
    filter: Entity<InputState>,
    name: Entity<InputState>,
    text: Entity<TextareaState>,
    variable: Entity<InputState>,
    page: usize,
    busy: bool,
    status: Option<&'static str>,
}

impl Workspace {
    pub(crate) fn ensure_library(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.command_library.is_none() {
            let owner = cx.weak_entity();
            self.command_library = Some(cx.new(|cx| Library::new(owner, win, cx)));
        }
    }

    pub(crate) fn toggle_library(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = false;
        self.server_view.commands_visible = !self.server_view.commands_visible;
        if self.server_view.commands_visible {
            self.ensure_library(win, cx);
            if let Some(view) = &self.command_library {
                win.focus(&view.read(cx).filter.focus_handle(cx), cx);
            }
        } else {
            self.focus_after_tool_closed(win, cx);
        }
        cx.notify();
    }

    fn command_insert_target<'a>(&'a self, cx: &'a App) -> Option<&'a Entity<TextareaState>> {
        if !self.settings.command || self.files.is_empty() {
            return None;
        }
        let input = if let Some(dispatch) = &self.command_dispatch {
            let form = dispatch.read(cx);
            if form.active != self.active || form.direct || form.sending() || !form.valid_draft(cx)
            {
                return None;
            }
            &form.input
        } else {
            self.file_draft(cx)?
        };
        (!input.read(cx).is_composing()).then_some(input)
    }

    fn insert_command(&mut self, text: &str, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.command_insert_target(cx).cloned() else {
            return false;
        };
        input.update(cx, |input, cx| {
            input.replace(text.to_owned(), win, cx);
            input.focus(win, cx);
        });
        if let Some(dispatch) = &self.command_dispatch {
            dispatch.update(cx, |form, cx| {
                form.picker = false;
                cx.notify();
            });
        }
        true
    }
}

impl Dispatch {
    fn valid_draft(&self, cx: &App) -> bool {
        self.targets
            .iter()
            .find(|r| Some(r.id) == self.current)
            .is_none_or(|r| {
                r.shell
                    .upgrade()
                    .is_some_and(|s| s.read(cx).epoch == r.epoch && !s.read(cx).locked())
            })
    }
}

fn expand(body: &str, value: &str) -> Option<String> {
    let count = body.matches("{{value}}").count();
    if count == 0 {
        return Some(body.to_owned());
    }
    if value.is_empty()
        || value.contains(char::is_control)
        || body.len() - count * 9 + count.checked_mul(value.len())? > 65536
    {
        return None;
    }
    Some(body.replace("{{value}}", value))
}

impl Library {
    fn new(owner: WeakEntity<Workspace>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(win, cx).placeholder(label("snippet.search")));
        cx.subscribe(&filter, |s, _, _: &InputEvent, cx| {
            s.page = 0;
            cx.notify()
        })
        .detach();
        let name = cx.new(|cx| InputState::new(win, cx).placeholder(label("snippet.example")));
        let text = cx.new(|cx| TextareaState::new(win, cx).auto_grow(2, 6));
        let variable = cx.new(|cx| InputState::new(win, cx).placeholder(label("snippet.param")));
        for field in [&name, &variable] {
            cx.subscribe(field, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe(&text, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self::reload(cx);
        Self {
            owner,
            path: None,
            filter,
            saved: Entries::new(),
            imported: Entries::new(),
            page: 0,
            busy: true,
            status: None,
            name,
            text,
            variable,
        }
    }

    fn reload(cx: &mut Context<Self>) {
        let path = settings::config_file("terminal-commands.json");
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let path = path?;
                    store::load(&path).map(|entries| (path, entries))
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match loaded {
                    Ok((path, saved)) => {
                        s.page = 0;
                        s.status = None;
                        s.path = Some(path);
                        s.saved = saved;
                    }
                    Err(_) => {
                        s.path = None;
                        s.status = Some("snippet.error");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn new_command(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |input, cx| {
            input.set_value("", win, cx);
            input.focus(win, cx);
        });
        self.text
            .update(cx, |input, cx| input.set_value("", win, cx));
        self.variable
            .update(cx, |input, cx| input.set_value("", win, cx));
        self.status = None;
        cx.notify();
    }

    fn choose(&mut self, name: String, import: bool, win: &mut Window, cx: &mut Context<Self>) {
        let map = if import { &self.imported } else { &self.saved };
        let Some(body) = map.get(&name) else { return };
        self.name.update(cx, |s, cx| s.set_value(name, win, cx));
        self.text
            .update(cx, |s, cx| s.set_value(body.clone(), win, cx));
        self.variable.update(cx, |s, cx| s.set_value("", win, cx));
        self.status = None;
        cx.notify();
    }

    fn import(&mut self, _: &ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("legacy.pick").into()),
        });
        self.busy = true;
        cx.notify();
        cx.spawn_in(win, async move |owner, cx| {
            let result = if let Ok(Ok(Some(files))) = chosen.await
                && let Some(file) = files.into_iter().next()
            {
                Some(
                    cx.background_spawn(async move { store::legacy(&file) })
                        .await,
                )
            } else {
                None
            };
            let _ = owner.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Some(Ok(list)) => {
                        s.imported = list;
                        s.page = 0;
                        s.status = Some("snippet.imported")
                    }
                    Some(Err(_)) => s.status = Some("snippet.invalid"),
                    _ => {}
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn modify(&mut self, remove: bool, win: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        let body = self.text.read(cx).value().to_string();
        if self.busy {
            return;
        }
        if remove && !self.saved.contains_key(&name) || !remove && !store::valid(&name, &body) {
            self.status = Some("snippet.invalid");
            cx.notify();
            return;
        }
        let mut next = self.saved.clone();
        let confirm = if remove {
            next.remove(&name);
            true
        } else {
            next.insert(name.clone(), body).is_some()
        };
        if !confirm {
            self.commit(next, cx);
            return;
        }
        let weak = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let weak = weak.clone();
            let next = next.clone();
            d.confirm()
                .title(label(if remove {
                    "common.delete"
                } else {
                    "snippet.overwrite"
                }))
                .child(name.clone())
                .footer(commands::buttons("common.apply"))
                .on_ok(move |_, _, cx| {
                    let _ = weak.update(cx, |s, cx| s.commit(next.clone(), cx));
                    true
                })
        });
    }

    fn commit(&mut self, next: Entries, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            self.status = Some("snippet.error");
            cx.notify();
            return;
        };
        self.busy = true;
        cx.notify();
        let before = self.saved.clone();
        let job =
            cx.background_spawn(async move { store::update(&path, &before, &next).map(|_| next) });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |s, cx| {
                s.busy = false;
                s.status = Some(match result {
                    Ok(saved) => {
                        s.saved = saved;
                        s.page = 0;
                        "editor.versions.saved"
                    }
                    Err(_) => "snippet.error",
                });
                cx.notify()
            });
        })
        .detach();
    }

    fn insert(&mut self, _: &ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        let val = self.variable.read(cx).value();
        let Some(text) =
            expand(&self.text.read(cx).value(), &val).filter(|s| store::valid("draft", s))
        else {
            self.status = Some("snippet.invalid");
            cx.notify();
            return;
        };
        let ok = self
            .owner
            .update(cx, |workspace, cx| workspace.insert_command(&text, win, cx))
            .unwrap_or(false);
        if ok {
            self.status = None;
            cx.notify();
        } else {
            self.status = Some("terminal.missing");
            cx.notify()
        }
    }
}

impl Render for Library {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.filter.read(cx).value().trim().to_lowercase();
        let owner = self.owner.upgrade();
        let pinned = owner
            .as_ref()
            .is_some_and(|w| w.read(cx).server_view.commands_pinned);
        let has_target = owner
            .as_ref()
            .is_some_and(|w| w.read(cx).command_insert_target(cx).is_some());
        let name = self.name.read(cx).value();
        let body = self.text.read(cx).value();
        let parameterized = body.contains("{{value}}");
        let can_insert = has_target
            && !body.trim().is_empty()
            && (!parameterized || !self.variable.read(cx).value().is_empty());
        let pin_label = label(if pinned {
            "snippet.unpin"
        } else {
            "snippet.pin"
        });
        let mut list = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .bg(cx.theme().table)
            .rounded_md()
            .border_1()
            .border_color(cx.theme().table_row_border);
        let entries = [(true, &self.imported), (false, &self.saved)]
            .into_iter()
            .flat_map(|(legacy, map)| map.iter().map(move |(n, b)| (legacy, n, b)))
            .filter(|(_, name, body)| {
                query.is_empty()
                    || name.to_lowercase().contains(&query)
                    || body.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        let pages = entries.len().div_ceil(4).max(1);
        self.page = self.page.min(pages - 1);
        if entries.is_empty() {
            list = list.child(
                div()
                    .p_1()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(if self.busy {
                        "status.loading"
                    } else if query.is_empty() {
                        "snippet.empty"
                    } else {
                        "editor.search.no_matches"
                    })),
            );
        }
        for (i, (legacy, name, _)) in entries.into_iter().enumerate().skip(4 * self.page).take(4) {
            let name = name.clone();
            let caption = if legacy {
                format!("TOML · {name}")
            } else {
                name.clone()
            };
            list = list.child(
                Button::new(SharedString::from(format!("saved-command-{i}")))
                    .small()
                    .ghost()
                    .w_full()
                    .justify_start()
                    .selected(self.name.read(cx).value().as_str() == name)
                    .label(caption)
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(move |s, _, win, cx| s.choose(name.clone(), legacy, win, cx)),
                    ),
            );
        }
        let btn = |key: &'static str| {
            Button::new(key)
                .small()
                .disabled(self.busy)
                .label(label(key))
        };
        let pin = self.owner.clone();
        let close = self.owner.clone();
        let import = btn("snippet.import").on_click(cx.listener(Self::import));
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .p_2()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("snippet.library")),
                    )
                    .child(
                        Button::new("pin-library")
                            .small()
                            .ghost()
                            .icon(crate::assets::IconName::Pin)
                            .selected(pinned)
                            .toggled(pinned)
                            .tooltip(pin_label.clone())
                            .accessibility_label(pin_label)
                            .on_click(move |_, win, cx| {
                                let _ = pin.update(cx, |w, cx| {
                                    w.server_view.commands_pinned = !w.server_view.commands_pinned;
                                    win.focus(&w.server_focus, cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Button::new("close-library")
                            .small()
                            .ghost()
                            .icon(IconName::Close)
                            .accessibility_label(label("common.dismiss"))
                            .on_click(move |_, win, cx| {
                                let _ = close.update(cx, |w, cx| w.toggle_library(win, cx));
                            }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .id("library-content")
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                Input::new(&self.filter)
                                    .small()
                                    .cleanable(true)
                                    .aria_label(label("snippet.search")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .flex_wrap()
                                    .when(pages > 1, |d| {
                                        d.child(
                                            Button::new("snippet-prev")
                                                .small()
                                                .label("‹")
                                                .disabled(self.page == 0)
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    s.page = s.page.saturating_sub(1);
                                                    cx.notify()
                                                })),
                                        )
                                        .child(format!("{}/{pages}", self.page + 1))
                                        .child(
                                            Button::new("snippet-next")
                                                .small()
                                                .label("›")
                                                .disabled(self.page + 1 >= pages)
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    s.page = (s.page + 1).min(pages - 1);
                                                    cx.notify()
                                                })),
                                        )
                                    })
                                    .child(
                                        btn("snippet.new")
                                            .icon(crate::assets::IconName::Plus)
                                            .on_click(
                                                cx.listener(|s, _, win, cx| s.new_command(win, cx)),
                                            ),
                                    )
                                    .child(
                                        Button::new("snippet-refresh")
                                            .small()
                                            .compact()
                                            .ghost()
                                            .icon(crate::assets::IconName::RefreshCw)
                                            .tooltip(label("common.refresh"))
                                            .disabled(self.busy)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.busy = true;
                                                Self::reload(cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(import),
                            )
                            .child(list)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(label("snippet.name")),
                            )
                            .child(
                                Input::new(&self.name)
                                    .small()
                                    .aria_label(label("snippet.name")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(label("command.title")),
                            )
                            .child(
                                Textarea::new(&self.text)
                                    .small()
                                    .aria_label(label("command.title")),
                            )
                            .when(parameterized, |d| {
                                d.child(
                                    Input::new(&self.variable)
                                        .small()
                                        .aria_label(label("snippet.param")),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(label(if has_target {
                                        "snippet.help"
                                    } else if owner
                                        .as_ref()
                                        .is_some_and(|w| w.read(cx).settings.command)
                                    {
                                        "snippet.no_target"
                                    } else {
                                        "menu.requires.command"
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(label("snippet.warning")),
                            ),
                    ),
            )
            .when_some(self.status, |d, k| d.child(div().text_xs().child(label(k))))
            .child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_2()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_1()
                    .flex_wrap()
                    .child(
                        btn("editor.save")
                            .disabled(self.busy || name.trim().is_empty() || body.trim().is_empty())
                            .on_click(cx.listener(|s, _, win, cx| s.modify(false, win, cx))),
                    )
                    .child(
                        Button::new("delete")
                            .small()
                            .ghost()
                            .icon(crate::assets::IconName::Trash)
                            .tooltip(label("common.delete"))
                            .accessibility_label(label("common.delete"))
                            .disabled(self.busy || !self.saved.contains_key(name.trim()))
                            .on_click(cx.listener(|s, _, win, cx| s.modify(true, win, cx))),
                    )
                    .child(
                        btn("snippet.insert")
                            .disabled(self.busy || !can_insert)
                            .primary()
                            .on_click(cx.listener(Self::insert)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::expand;
    #[test]
    fn placeholders_are_literal_single_pass_and_bounded() {
        assert_eq!(
            expand("echo {{value}}", "$HOME {{value}}").unwrap(),
            "echo $HOME {{value}}"
        );
        assert!(expand("echo {{value}}", "").is_none());
        assert!(expand("echo {{value}}", "a\nb").is_none());
        assert!(expand(&"{{value}}".repeat(4096), "0123456789abcdefgh").is_none());
    }
}
