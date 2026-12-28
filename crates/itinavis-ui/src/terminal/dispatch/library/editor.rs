//! An editor belongs to its dialog, so focus can leave a floating command list.
use super::*;
mod powershell;
use gpui_kit::base::input::TextDecorationCollection;
use gpui_kit::component::{
    color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect},
    dialog::DialogId,
    input::{Editor, EditorState},
    scroll::ScrollableElement,
};
use itinavis_ui_components::DropdownMenu;

struct CommandEditor {
    dialog: Option<DialogId>,
    source: Option<CommandKey>,
    name: Entity<InputState>,
    text: Entity<EditorState>,
    powershell: TextDecorationCollection,
    prompt: Entity<InputState>,
    description: Entity<InputState>,
    color: Entity<ColorPickerState>,
    hide_tooltip: bool,
    send_string: bool,
    show_help: bool,
    language: String,
    busy: bool,
    error: Option<&'static str>,
}

fn syntax(language: &str) -> &'static str {
    match language {
        "bash" | "sh" => "bash",
        "cmd" => "bat",
        _ => "text",
    }
}

fn language_title(language: &str) -> String {
    match language {
        "bash" => "Bash",
        "sh" => "SH",
        "cmd" => "CMD",
        "powershell" => "PowerShell",
        _ => return label("snippet.plain"),
    }
    .to_owned()
}

impl CommandEditor {
    fn new(
        source: Option<CommandKey>,
        command: Option<&Command>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let language = command.map_or("plain", Command::language);
        let name = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("snippet.example"))
                .default_value(
                    source
                        .as_ref()
                        .map(|key| key.name.clone())
                        .unwrap_or_default(),
                )
        });
        let options = command.map(Command::options).cloned().unwrap_or_default();
        let description = cx.new(|cx| InputState::new(win, cx).default_value(options.description));
        let color = cx.new(|cx| {
            let field = ColorPickerState::new(win, cx);
            match options.icon_color {
                Some(value) => field.default_value(rgb(value)),
                None => field,
            }
        });
        cx.subscribe(&color, |_, _, _: &ColorPickerEvent, cx| cx.notify())
            .detach();
        let text = cx.new(|cx| {
            let mut editor = EditorState::new(win, cx)
                .line_number(true)
                .soft_wrap(true)
                .default_value(command.map_or("", Command::body).to_owned());
            editor.set_highlighter(syntax(language), cx);
            editor
        });
        let prompt = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("snippet.prompt_example"))
                .default_value(
                    command
                        .and_then(Command::prompt)
                        .unwrap_or_default()
                        .to_owned(),
                )
        });
        let powershell = text.update(cx, |input, cx| {
            let styles = if language == "powershell" {
                powershell::highlights(&input.value(), cx)
            } else {
                vec![]
            };
            input.create_decorations_collection(styles, cx)
        });
        cx.subscribe(&text, |form, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if form.language == "powershell" {
                    form.highlight_powershell(cx);
                }
                cx.notify();
            }
        })
        .detach();
        Self {
            dialog: None,
            source,
            name,
            text,
            powershell,
            prompt,
            description,
            color,
            hide_tooltip: options.hide_tooltip,
            send_string: options.send_string,
            show_help: false,
            language: language.to_owned(),
            busy: false,
            error: None,
        }
    }

    fn highlight_powershell(&self, cx: &mut App) {
        self.powershell
            .set(powershell::highlights(&self.text.read(cx).value(), cx), cx);
    }

    fn set_state(&mut self, busy: bool, error: Option<&'static str>, cx: &mut Context<Self>) {
        self.busy = busy;
        self.error = error;
        cx.notify();
    }

    fn function_picker(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let string = self.send_string;
        Button::new("snippet.function")
            .small()
            .disabled(self.busy)
            .dropdown_caret(true)
            .label(label(if string {
                "snippet.string"
            } else {
                "snippet.command"
            }))
            .accessibility_label(label("snippet.function"))
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                for (send_string, key) in [(false, "snippet.command"), (true, "snippet.string")] {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label(key))
                            .checked(send_string == string)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |form, cx| {
                                    form.send_string = send_string;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn language_picker(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let current = self.language.clone();
        Button::new("snippet.language")
            .small()
            .disabled(self.busy)
            .dropdown_caret(true)
            .label(language_title(&current))
            .accessibility_label(label("snippet.language"))
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                for language in ["plain", "sh", "bash", "cmd", "powershell"] {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(language_title(language))
                            .checked(language == current)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |form, cx| {
                                    form.language = language.to_owned();
                                    form.text.update(cx, |input, cx| {
                                        input.set_highlighter(syntax(language), cx);
                                    });
                                    if language == "powershell" {
                                        form.highlight_powershell(cx);
                                    } else {
                                        form.powershell.clear(cx);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
    }
}

impl Render for CommandEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parameterized = self.text.read(cx).value().contains(PARAMETER);
        let hint = |key| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label(key))
        };
        div()
            .id("command-editor")
            .test_support()
            .size_full()
            .min_h_0()
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(hint("snippet.name"))
            .child(
                Input::new(&self.name)
                    .id("snippet.name")
                    .disabled(self.busy)
                    .small()
                    .aria_label(label("snippet.name")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(hint("snippet.function"))
                    .child(self.function_picker(cx))
                    .child(div().flex_1())
                    .child(hint("snippet.language"))
                    .child(self.language_picker(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(hint("command.title"))
                    .child(
                        Button::new("snippet.insert-param")
                            .small()
                            .disabled(self.busy)
                            .label(label("snippet.insert_param"))
                            .on_click(cx.listener(|s, _, win, cx| {
                                s.text.update(cx, |input, cx| {
                                    input.replace(PARAMETER, win, cx);
                                    input.focus(win, cx);
                                });
                                if s.language == "powershell" {
                                    s.highlight_powershell(cx);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("snippet.clear-body")
                            .small()
                            .disabled(self.busy)
                            .label(label("snippet.clear_body"))
                            .on_click(cx.listener(|s, _, win, cx| {
                                s.text.update(cx, |input, cx| {
                                    input.select_all(win, cx);
                                    input.replace("", win, cx);
                                    input.focus(win, cx);
                                });
                                cx.notify();
                            })),
                    )
                    .when(self.send_string, |d| {
                        d.child(
                            Button::new("snippet.sequences")
                                .small()
                                .label(label("snippet.sequences"))
                                .selected(self.show_help)
                                .toggled(self.show_help)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.show_help = !s.show_help;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(self.send_string, |d| {
                d.child(hint("snippet.string_hint"))
                    .when(self.show_help, |d| d.child(hint("snippet.sequence_help")))
            })
            .child(
                div()
                    .id("snippet.body")
                    .test_support()
                    .flex_1()
                    .min_h(rems(6.))
                    .font_family(FONT)
                    .child(
                        Editor::new(&self.text)
                            .h(relative(1.))
                            .readonly(self.busy)
                            .aria_label(label("command.title")),
                    ),
            )
            .child(hint("snippet.help"))
            .when(parameterized, |d| {
                d.child(hint("snippet.prompt")).child(
                    Input::new(&self.prompt)
                        .id("snippet.prompt")
                        .disabled(self.busy)
                        .small()
                        .aria_label(label("snippet.prompt")),
                )
            })
            .child(hint("snippet.description"))
            .child(
                Input::new(&self.description)
                    .id("snippet.description")
                    .small()
                    .disabled(self.busy)
                    .aria_label(label("snippet.description")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(hint("snippet.icon_color"))
                    .child(
                        div().w(rems(9.)).child(
                            ColorSelect::new(&self.color)
                                .small()
                                .placeholder(label("snippet.default_color"))
                                .accessibility_label(label("snippet.icon_color")),
                        ),
                    )
                    .child(
                        Button::new("snippet.default_color")
                            .small()
                            .ghost()
                            .label(label("snippet.default_color"))
                            .disabled(self.busy || self.color.read(cx).value().is_none())
                            .on_click(cx.listener(|s, _, win, cx| {
                                s.color.update(cx, |f, cx| f.clear_value(win, cx));
                                cx.notify();
                            })),
                    )
                    .child(
                        crate::controls::Checkbox::new("snippet.hide_tooltip")
                            .disabled(self.busy)
                            .label(label("snippet.hide_tooltip"))
                            .checked(self.hide_tooltip)
                            .on_change(cx.listener(|s, checked: &bool, _, cx| {
                                s.hide_tooltip = *checked;
                                cx.notify();
                            })),
                    ),
            )
            .child(hint("snippet.warning"))
            .when_some(self.error, |d, key| {
                d.child(hint(key).text_color(cx.theme().danger))
            })
    }
}

impl Library {
    pub(super) fn edit_command(
        &mut self,
        key: Option<CommandKey>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_editor(key, "", win, cx);
    }

    pub(super) fn open_editor(
        &mut self,
        key: Option<CommandKey>,
        folder: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let command = if let Some(key) = &key {
            let entries = if key.imported {
                &self.imported
            } else {
                &self.saved
            };
            let Some(command) = entries.get(&key.name) else {
                return;
            };
            Some(command)
        } else {
            None
        };
        let title = if key.is_some() {
            "snippet.edit_title"
        } else {
            "snippet.new_title"
        };
        let form = cx.new(|cx| CommandEditor::new(key, command, win, cx));
        if !folder.is_empty() {
            form.read(cx)
                .name
                .clone()
                .update(cx, |field, cx| field.set_value(folder.to_owned(), win, cx));
        }
        let focus = if command.is_some() {
            form.read(cx).text.focus_handle(cx)
        } else {
            form.read(cx).name.focus_handle(cx)
        };
        let owner = cx.weak_entity();
        let editor = form.clone();
        let id = win.open_dialog(cx, move |dialog, win, cx| {
            let body = editor.clone();
            let cancel = editor.clone();
            let submit = editor.clone();
            let owner = owner.clone();
            crate::controls::workspace_dialog(dialog, win, cx, 46., 40.)
                .overlay_closable(false)
                .title(label(title))
                .content(move |d, _, _| d.min_h_0().overflow_hidden().child(body.clone()))
                .footer(commands::buttons("editor.save"))
                .on_cancel(move |_, _, cx| !cancel.read(cx).busy)
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |library, cx| {
                        library.save_command(submit.clone(), win, cx)
                    });
                    false
                })
        });
        form.update(cx, |s, _| s.dialog = Some(id));
        win.focus(&focus, cx);
    }

    fn save_command(
        &mut self,
        editor: Entity<CommandEditor>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let form = editor.read(cx);
        let name = form.name.read(cx).value().trim().to_owned();
        let command = Command::new(
            form.text.read(cx).value().to_string(),
            &form.prompt.read(cx).value(),
        )
        .with_options(
            &form.language,
            store::CommandOptions {
                icon_color: form.color.read(cx).value().map(packed),
                description: form.description.read(cx).value().trim().to_owned(),
                hide_tooltip: form.hide_tooltip,
                send_string: form.send_string,
            },
        );
        if !command.valid(&name) {
            editor.update(cx, |form, cx| {
                form.set_state(false, Some("snippet.invalid"), cx)
            });
            return;
        }
        let same_command = form
            .source
            .as_ref()
            .is_some_and(|key| !key.imported && key.name == name);
        let mut next = self.saved.clone();
        if next.insert(name.clone(), command).is_some() && !same_command {
            self.confirm_change(next, vec![name], Some(editor), win, cx);
        } else {
            self.commit(
                catalog::Change {
                    entries: next,
                    selected: name,
                    ..Default::default()
                },
                Some(editor),
                win,
                cx,
            );
        }
    }

    pub(super) fn delete_command(
        &mut self,
        key: &CommandKey,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || key.imported || self.path.is_none() {
            return;
        }
        if self.marked.contains(&key.name) {
            self.delete_marked(win, cx);
            return;
        }
        let mut next = self.saved.clone();
        let names = next
            .ordered()
            .into_iter()
            .filter(|n| catalog::contains(&key.name, n))
            .collect::<Vec<_>>();
        if !names.is_empty() {
            next.delete_path(&key.name);
            self.confirm_change(next, names, None, win, cx);
        }
    }

    pub(super) fn delete_marked(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.marked.is_empty() || self.path.is_none() {
            return;
        }
        let mut next = self.saved.clone();
        next.retain(|name, _| !self.marked.contains(name));
        next.tree.manual.retain(|name| !self.marked.contains(name));
        self.confirm_change(next, self.marked.iter().cloned().collect(), None, win, cx);
    }

    fn confirm_change(
        &mut self,
        next: Entries,
        names: Vec<String>,
        editor: Option<Entity<CommandEditor>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let next = Arc::new(next);
        let before = Arc::new(self.saved.clone());
        win.open_alert_dialog(cx, move |d, win, _| {
            let weak = weak.clone();
            let next = next.clone();
            let before = before.clone();
            let editor = editor.clone();
            let name = names[0].clone();
            let deleting = editor.is_none();
            d.confirm()
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 32.))
                .title(label(if name.ends_with('/') {
                    "snippet.confirm_delete_folder"
                } else if names.len() > 1 {
                    "snippet.confirm_delete_many"
                } else if deleting {
                    "snippet.confirm_delete"
                } else {
                    "snippet.overwrite"
                }))
                .when(deleting && !name.ends_with('/'), |d| {
                    d.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                        label("snippet.selected").replace("{count}", &names.len().to_string()),
                    ))
                })
                .child(
                    div()
                        .id("snippet.confirm-list")
                        .text_sm()
                        .max_h((win.viewport_size().height * 0.4).min(win.rem_size() * 17.))
                        .overflow_y_scroll()
                        .children(names.iter().map(|path| {
                            div()
                                .id(SharedString::from(format!("confirm-command-{path}")))
                                .test_support()
                                .aria_label(path.clone())
                                .py_1()
                                .child(path.clone())
                        })),
                )
                .footer(if deleting {
                    commands::buttons("snippet.delete")
                        .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                } else {
                    commands::buttons("editor.save")
                })
                .on_ok(move |_, win, cx| {
                    let _ = weak.update(cx, |s, cx| {
                        if !s.busy && s.saved == *before {
                            s.commit(
                                catalog::Change {
                                    entries: (*next).clone(),
                                    selected: if deleting {
                                        String::new()
                                    } else {
                                        name.clone()
                                    },
                                    ..Default::default()
                                },
                                editor.clone(),
                                win,
                                cx,
                            );
                        } else {
                            s.status = Some("snippet.error");
                            cx.notify();
                        }
                    });
                    true
                })
        });
    }

    pub(super) fn commit_tree(
        &mut self,
        change: catalog::Change,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || !change.entries.valid() {
            self.status = Some("snippet.invalid_path");
            cx.notify();
            return;
        }
        self.commit(change, None, win, cx);
    }

    fn commit(
        &mut self,
        change: catalog::Change,
        editor: Option<Entity<CommandEditor>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let catalog::Change {
            entries: next,
            selected: name,
            renamed,
        } = change;
        let Some(path) = self.path.clone() else {
            if let Some(editor) = editor {
                editor.update(cx, |form, cx| {
                    form.set_state(false, Some("snippet.error"), cx)
                });
            }
            return;
        };
        if let Some(editor) = &editor {
            editor.update(cx, |form, cx| form.set_state(true, None, cx));
        }
        self.busy = true;
        cx.notify();
        let before = self.saved.clone();
        let job =
            cx.background_spawn(async move { store::update(&path, &before, &next).map(|_| next) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |s, win, cx| {
                s.busy = false;
                match result {
                    Ok(saved) => {
                        s.saved = saved;
                        if s.clipboard.as_ref().is_some_and(|clip| clip.cut) {
                            s.clipboard = None;
                        }
                        s.notify_toolbar(cx);
                        s.clear_marks();
                        s.back_to_list(cx);
                        if let Some(editor) = editor {
                            if let Some(id) = editor.read(cx).dialog {
                                win.close_dialog_by_id(id, cx);
                            }
                            if !s.saved[&name].matches(&name, &s.query(cx)) {
                                s.filter
                                    .update(cx, |input, cx| input.set_value("", win, cx));
                            }
                            s.reveal_command(
                                &CommandKey {
                                    name,
                                    imported: false,
                                },
                                cx,
                            );
                            if s.owner.upgrade().is_some_and(|owner| {
                                owner.read(cx).server_focus.contains_focused(win, cx)
                            }) {
                                win.focus(&s.filter.focus_handle(cx), cx);
                            }
                        } else {
                            s.finish_tree_change(name, renamed, win, cx);
                        }
                        s.status.get_or_insert("editor.versions.saved");
                    }
                    Err(_) => {
                        if let Some(editor) = editor {
                            editor.update(cx, |form, cx| {
                                form.set_state(false, Some("snippet.error"), cx)
                            });
                        } else {
                            s.status = Some("snippet.error");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
