use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    input::InputEvent,
    popover::Popover,
    radio::{Radio, RadioGroup},
};
use itinavis_ui_components::DropdownMenu;
use std::collections::HashMap;

const OPS: &[(Op, &str)] = &[
    (Op::Contains, "search.plugin.operator.contains"),
    (Op::NotContains, "search.plugin.operator.not_contains"),
    (Op::ContainsCase, "search.plugin.operator.contains_case"),
    (
        Op::NotContainsCase,
        "search.plugin.operator.not_contains_case",
    ),
    (Op::Equal, "search.plugin.operator.equal"),
    (Op::NotEqual, "search.plugin.operator.not_equal"),
    (Op::EqualCase, "search.plugin.operator.equal_case"),
    (Op::NotEqualCase, "search.plugin.operator.not_equal_case"),
    (Op::Regex, "search.plugin.operator.regex"),
    (Op::NotRegex, "search.plugin.operator.not_regex"),
    (Op::Less, "search.plugin.operator.lt"),
    (Op::LessEqual, "search.plugin.operator.le"),
    (Op::Greater, "search.plugin.operator.gt"),
    (Op::GreaterEqual, "search.plugin.operator.ge"),
];

const PAIR_OPS: &[(Op, &str)] = &[
    (Op::Equal, "search.plugin.fields.pair_yes"),
    (Op::NotEqual, "search.plugin.fields.pair_no"),
];

struct Row {
    field: Field,
    op: Op,
    input: Entity<InputState>,
}

impl Row {
    fn new(rule: Rule, win: &mut Window, cx: &mut Context<Search>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("search.plugin.value"))
                .default_value(rule.value)
        });
        cx.subscribe(&input, |s, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                s.reset(cx);
            }
        })
        .detach();
        Self {
            field: rule.field,
            op: rule.op,
            input,
        }
    }
}

enum Catalog {
    Loading,
    Fields(Vec<String>),
    Failed,
}

pub(in crate::search) struct Editor {
    pub(in crate::search) enabled: bool,
    any: bool,
    rows: Vec<Row>,
    duplicate: Field,
    catalogs: HashMap<String, Catalog>,
}

impl Editor {
    pub(in crate::search) fn new(
        mut spec: Spec,
        win: &mut Window,
        cx: &mut Context<Search>,
    ) -> Self {
        if spec.rules.is_empty() {
            spec.rules.push(Rule::default());
        }
        Self {
            enabled: spec.enabled,
            any: spec.any,
            duplicate: spec.duplicate,
            rows: spec
                .rules
                .into_iter()
                .map(|r| Row::new(r, win, cx))
                .collect(),
            catalogs: HashMap::new(),
        }
    }

    pub(in crate::search) fn snapshot(&self, cx: &App) -> Spec {
        Spec {
            enabled: self.enabled,
            any: self.any,
            duplicate: self.duplicate.clone(),
            rules: self
                .rows
                .iter()
                .map(|r| Rule {
                    field: r.field.clone(),
                    op: r.op,
                    value: r.input.read(cx).value().to_string(),
                })
                .collect(),
        }
    }

    fn discover(&mut self, provider: &'static Addon, cx: &mut Context<Search>) {
        if matches!(self.catalogs.get(&provider.id), Some(Catalog::Loading)) {
            return;
        }
        self.catalogs.insert(provider.id.clone(), Catalog::Loading);
        let job = cx.background_spawn(async move { wdx::field_names(provider) });
        cx.spawn(async move |owner, cx| {
            let names = job.await;
            let _ = owner.update(cx, |s, cx| {
                let editor = &mut s.plugins;
                if !matches!(editor.catalogs.get(&provider.id), Some(Catalog::Loading)) {
                    return;
                }
                let catalog = match names {
                    Ok(names) if !names.is_empty() => {
                        for field in editor
                            .rows
                            .iter_mut()
                            .map(|r| &mut r.field)
                            .chain(std::iter::once(&mut editor.duplicate))
                        {
                            if field.provider == provider.id && field.name.is_empty() {
                                field.name.clone_from(&names[0]);
                            }
                        }
                        Catalog::Fields(names)
                    }
                    _ => Catalog::Failed,
                };
                editor.catalogs.insert(provider.id.clone(), catalog);
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, target: Target, choice: Choice, cx: &mut Context<Search>) {
        let field = match target {
            Target::Duplicate => &mut self.duplicate,
            Target::Rule(id) => {
                let Some(row) = self.rows.iter_mut().find(|r| r.input.entity_id() == id) else {
                    return;
                };
                if let Choice::Operation(op) = choice {
                    row.op = op;
                    return;
                }
                if row.field.provider == BUILTIN
                    && matches!(&choice, Choice::Field(key) if key == "paired_extension")
                {
                    row.op = Op::Equal;
                }
                &mut row.field
            }
        };
        match choice {
            Choice::Builtin => *field = Field::default(),
            Choice::Provider(addon) => {
                if field.provider != addon.id {
                    field.provider.clone_from(&addon.id);
                    field.name.clear();
                }
                if let Some(Catalog::Fields(names)) = self.catalogs.get(&addon.id) {
                    if field.name.is_empty() {
                        field.name.clone_from(&names[0]);
                    }
                } else {
                    self.discover(addon, cx);
                }
            }
            Choice::Field(name) => field.name = name,
            Choice::Operation(_) => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Target {
    Rule(EntityId),
    Duplicate,
}

#[derive(Clone)]
enum Choice {
    Builtin,
    Provider(&'static Addon),
    Field(String),
    Operation(Op),
}

fn row() -> Div {
    div().flex().min_w_0().items_center().gap_1p5()
}

impl Search {
    pub(in crate::search) fn focus_plugins(&self, win: &mut Window, cx: &mut App) {
        if self.plugins.enabled {
            self.plugins.rows[0]
                .input
                .update(cx, |f, cx| f.focus(win, cx));
        } else {
            win.focus(&self.focus_handle, cx);
        }
    }

    fn plugin_picker(
        &self,
        id: &'static str,
        target: Target,
        caption: String,
        choices: impl Fn(&Editor) -> Vec<(String, bool, Choice)> + 'static,
        cx: &Context<Self>,
    ) -> Popover {
        let owner = cx.weak_entity();
        let (key, enabled) = match target {
            Target::Rule(key) => (key, self.plugins.enabled),
            Target::Duplicate => (cx.entity_id(), self.rules.dup_plugin),
        };
        Button::new((id, key))
            .small()
            .compact()
            .disabled(!enabled)
            .w_full()
            .accessibility_label(format!("{} · {caption}", label(id)))
            .tooltip(caption.clone())
            .label(caption)
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, cx| {
                let Some(search) = owner.upgrade() else {
                    return menu;
                };
                for (title, checked, choice) in choices(&search.read(cx).plugins) {
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(title).checked(checked).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                s.plugins.choose(target, choice.clone(), cx);
                                s.reset(cx);
                            });
                        },
                    ));
                }
                menu.scrollable(true)
            })
    }

    fn plugin_field(&self, target: Target, field: &Field, cx: &Context<Self>) -> Div {
        let local = !self.rules.archives
            && self
                .root
                .source
                .upgrade()
                .is_some_and(|s| !s.is_remote() && s.local_staging());
        let provider = field.provider.clone();
        let builtin = provider == BUILTIN;
        let addon = wdx::providers().find(|a| a.id == provider);
        let title = if builtin {
            "Itinavis".into()
        } else {
            addon.map_or_else(|| provider.clone(), |a| a.title.clone())
        };
        let field_title = if builtin {
            fields::available(local)
                .find(|(k, _)| *k == field.name)
                .map_or_else(
                    || label("search.plugin.error.missing_field"),
                    |(_, key)| label(key),
                )
        } else if !local || addon.is_none() {
            label("search.plugin.error.missing_field")
        } else {
            match self.plugins.catalogs.get(&provider) {
                Some(Catalog::Loading) => label("status.loading"),
                Some(Catalog::Failed) => label("search.plugin.retry"),
                _ => field.name.replace('.', " · "),
            }
        };
        let name = field.name.clone();
        row()
            .flex_1()
            .min_w(rems(14.))
            .child(div().min_w_0().w(relative(0.4)).child(self.plugin_picker(
                "search.plugin.provider",
                target,
                title,
                move |_| {
                    let mut choices = vec![("Itinavis".into(), builtin, Choice::Builtin)];
                    if local {
                        choices.extend(wdx::providers().map(|a| {
                            (
                                a.title.clone(),
                                Some(a.id.as_str()) == addon.map(|p| p.id.as_str()),
                                Choice::Provider(a),
                            )
                        }));
                    }
                    choices
                },
                cx,
            )))
            .child(div().min_w_0().flex_1().child(self.plugin_picker(
                "search.plugin.field",
                target,
                field_title,
                move |editor| {
                    if builtin {
                        fields::available(local)
                            .filter(|(key, _)| {
                                *key != "paired_extension" || matches!(target, Target::Rule(_))
                            })
                            .map(|(key, caption)| {
                                (label(caption), key == name, Choice::Field(key.into()))
                            })
                            .collect()
                    } else if !local || addon.is_none() {
                        vec![("Itinavis".into(), false, Choice::Builtin)]
                    } else if let Some(Catalog::Fields(names)) = editor.catalogs.get(&provider) {
                        names
                            .iter()
                            .map(|id| {
                                (
                                    id.replace('.', " · "),
                                    *id == name,
                                    Choice::Field(id.clone()),
                                )
                            })
                            .collect()
                    } else {
                        addon
                            .map(|a| (label("search.plugin.load"), false, Choice::Provider(a)))
                            .into_iter()
                            .collect()
                    }
                },
                cx,
            )))
    }

    fn plugin_row(&self, i: usize, rule: &Row, cx: &Context<Self>) -> Div {
        let key = rule.input.entity_id();
        let target = Target::Rule(key);
        let enabled = self.plugins.enabled;
        let op = rule.op;
        let choices = if rule.field.provider == BUILTIN && rule.field.name == "paired_extension" {
            PAIR_OPS
        } else {
            OPS
        };
        let operations = choices
            .iter()
            .find(|(v, _)| *v == op)
            .map_or("", |(_, k)| *k);
        let move_rule = |up: bool| {
            let (id, icon, new) = if up {
                (
                    "search.plugin.up",
                    assets::IconName::ArrowUp,
                    i.checked_sub(1),
                )
            } else {
                (
                    "search.plugin.down",
                    assets::IconName::ArrowDown,
                    (i + 1 < self.plugins.rows.len()).then_some(i + 1),
                )
            };
            Button::new((id, key))
                .small()
                .compact()
                .ghost()
                .icon(icon)
                .accessibility_label(label(id))
                .tooltip(label(id))
                .disabled(!enabled || new.is_none())
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(j) = new {
                        s.plugins.rows.swap(i, j);
                        s.reset(cx);
                    }
                }))
        };
        row()
            .flex_shrink_0()
            .flex_wrap()
            .child(self.plugin_field(target, &rule.field, cx))
            .child(
                row()
                    .flex_1()
                    .min_w(rems(17.))
                    .child(div().w(relative(0.44)).min_w_0().child(self.plugin_picker(
                        "search.plugin.op",
                        target,
                        label(operations),
                        move |_| {
                            choices
                                .iter()
                                .map(|(v, k)| (label(k), *v == op, Choice::Operation(*v)))
                                .collect()
                        },
                        cx,
                    )))
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&rule.input)
                                .id(("search.plugin.value", key))
                                .small()
                                .disabled(!enabled)
                                .aria_label(format!("{} {}", label("search.plugin.value"), i + 1))
                                .cleanable(true),
                        ),
                    ),
            )
            .child(
                row()
                    .gap_0()
                    .child(move_rule(true))
                    .child(move_rule(false))
                    .child(
                        Button::new(("search.plugin.delete", key))
                            .small()
                            .compact()
                            .ghost()
                            .icon(assets::IconName::Trash)
                            .tooltip(label("search.plugin.delete"))
                            .accessibility_label(label("search.plugin.delete"))
                            .disabled(!enabled)
                            .on_click(cx.listener(move |s, _, win, cx| {
                                s.plugins.rows.remove(i);
                                if s.plugins.rows.is_empty() {
                                    s.plugins.enabled = false;
                                    s.plugins.rows.push(Row::new(Rule::default(), win, cx));
                                }
                                s.focus_plugins(win, cx);
                                s.reset(cx);
                            })),
                    ),
            )
    }

    pub(in crate::search) fn plugin_form(&self, cx: &Context<Self>) -> Div {
        let editor = &self.plugins;
        let rules = crate::form_section(label("search.rules"), cx)
            .gap_2()
            .child(
                row()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        Checkbox::new("search.plugin.enable")
                            .checked(editor.enabled)
                            .label(label("search.plugin.enable"))
                            .on_click(cx.listener(|s, enabled: &bool, win, cx| {
                                s.plugins.enabled = *enabled;
                                s.focus_plugins(win, cx);
                                s.reset(cx);
                            })),
                    )
                    .child(
                        RadioGroup::horizontal("search_plugin_join")
                            .selected_index(Some(usize::from(editor.any)))
                            .disabled(!editor.enabled)
                            .child(
                                Radio::new("search.plugin.all").label(label("search.plugin.all")),
                            )
                            .child(
                                Radio::new("search.plugin.any").label(label("search.plugin.any")),
                            )
                            .on_click(cx.listener(|s, index: &usize, _, cx| {
                                s.plugins.any = *index == 1;
                                s.reset(cx);
                            })),
                    ),
            )
            .child(
                div().flex().flex_col().gap_1p5().min_w_0().children(
                    editor
                        .rows
                        .iter()
                        .enumerate()
                        .map(|(i, r)| self.plugin_row(i, r, cx)),
                ),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(
                        Button::new("search.plugin.add")
                            .small()
                            .compact()
                            .icon(assets::IconName::Plus)
                            .disabled(editor.rows.len() >= MAX_RULES)
                            .label(label("search.plugin.add"))
                            .on_click(cx.listener(|s, _, win, cx| {
                                if !s.plugins.enabled {
                                    s.plugins.enabled = true;
                                    s.focus_plugins(win, cx);
                                } else if s.plugins.rows.len() < MAX_RULES {
                                    let row = Row::new(Rule::default(), win, cx);
                                    row.input.update(cx, |f, cx| f.focus(win, cx));
                                    s.plugins.rows.push(row);
                                }
                                s.reset(cx);
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("search.plugin.hint")),
                    ),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .child(rules)
            .child(
                crate::form_section(label("search.duplicates.title"), cx).child(
                    row()
                        .flex_wrap()
                        .child(
                            Checkbox::new("search.plugin.duplicate")
                                .checked(self.rules.dup_plugin)
                                .label(label("search.plugin.duplicate"))
                                .on_click(cx.listener(|s, enabled: &bool, _, cx| {
                                    s.rules.dup_plugin = *enabled;
                                    s.reset(cx);
                                })),
                        )
                        .child(
                            div()
                                .max_w(rems(24.))
                                .flex_1()
                                .min_w(rems(14.))
                                .child(self.plugin_field(Target::Duplicate, &editor.duplicate, cx)),
                        ),
                ),
            )
    }
}
