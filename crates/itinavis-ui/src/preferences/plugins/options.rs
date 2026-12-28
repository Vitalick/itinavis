use super::*;
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_plugins::Setting;
use itinavis_ui_components::DropdownMenu;
use serde_json::Value;

impl Plugins {
    pub(super) fn load(&mut self, draft: Draft, win: &mut Window, cx: &mut Context<Preferences>) {
        for entry in registry().entries().iter().filter(|e| configurable(e)) {
            for field in entry
                .settings()
                .iter()
                .filter(|f| f.default.is_string() && f.choices.is_empty())
            {
                let key = (entry.id.as_str(), field.key.as_str());
                let value = draft.value(key.0, key.1).unwrap_or(&field.default);
                self.inputs.insert(
                    key,
                    cx.new(|cx| {
                        InputState::new(win, cx)
                            .default_value(value.as_str().unwrap_or_default().to_owned())
                    }),
                );
            }
        }
        self.draft = Some(draft);
    }

    pub(in crate::preferences) fn reset(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Preferences>,
    ) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        for entry in registry().entries().iter().filter(|e| configurable(e)) {
            if self.detail != Some(entry.id.as_str()) {
                continue;
            }
            for field in entry.settings() {
                draft.set(&entry.id, &field.key, field.default.clone());
                if let Some(input) = self.inputs.get(&(entry.id.as_str(), field.key.as_str())) {
                    input.update(cx, |input, cx| {
                        input.set_value(
                            field.default.as_str().unwrap_or_default().to_owned(),
                            win,
                            cx,
                        )
                    });
                }
            }
        }
    }

    pub(super) fn read_inputs(&mut self, cx: &App) -> Result<(), String> {
        if let Some(draft) = &mut self.draft {
            for (&(id, key), input) in &self.inputs {
                let value = input.read(cx).value();
                if value.len() > 1024 || value.chars().any(char::is_control) {
                    return Err(format!("{} · {id} / {key}", label("plugins.invalid_text")));
                }
                draft.set(id, key, Value::String(value.to_string()));
            }
        }
        Ok(())
    }
}

impl Preferences {
    pub(super) fn plugin_options(
        &self,
        entry: &'static Entry,
        draft: &Draft,
        lang: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut fields: Vec<_> = entry.settings().iter().collect();
        if !query.is_empty()
            && fields
                .iter()
                .any(|f| plugin_settings::matches_field(f, lang, &query))
        {
            fields.retain(|f| plugin_settings::matches_field(f, lang, &query));
        }
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_3()
            .pb_2()
            .children(fields.into_iter().map(|field| {
                let value = draft.value(&entry.id, &field.key).unwrap_or(&field.default);
                let caption = field.description(lang);
                let item = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .child(self.option_control(entry.id.as_str(), field, value, lang, cx))
                    .when(!caption.is_empty(), |d| {
                        d.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(caption),
                        )
                    })
                    .into_any_element();
                if !query.is_empty() && plugin_settings::matches_field(field, lang, &query) {
                    Self::highlight_setting(item, &format!("{}/{}", entry.id, field.key), cx)
                } else {
                    item
                }
            }))
    }

    fn option_control(
        &self,
        id: &'static str,
        field: &'static Setting,
        value: &Value,
        lang: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = field.key.as_str();
        let element = SharedString::from(format!("plugin-option-{id}/{key}"));
        let name = field.name(lang);
        if let Some(checked) = value.as_bool() {
            return Checkbox::new(element)
                .label(name)
                .checked(checked)
                .on_change(cx.listener(move |form, checked, _, cx| {
                    if let Some(draft) = &mut form.plugins.draft {
                        draft.set(id, key, Value::Bool(*checked));
                        cx.notify();
                    }
                }))
                .into_any_element();
        }
        let row = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(FontWeight::MEDIUM).child(name));
        if let Some(input) = self.plugins.inputs.get(&(id, key)) {
            return row
                .child(
                    Input::new(input)
                        .id(element)
                        .aria_label(name)
                        .small()
                        .cleanable(true),
                )
                .into_any_element();
        }
        let selected = field
            .choices
            .iter()
            .find(|c| Some(c.value.as_str()) == value.as_str());
        let owner = cx.weak_entity();
        row.items_start()
            .child(
                Button::new(element)
                    .small()
                    .dropdown_caret(true)
                    .accessibility_label(name)
                    .label(selected.map_or(name, |c| c.name(lang)))
                    .dropdown_menu(move |mut menu, _, _| {
                        for choice in &field.choices {
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(choice.name(lang))
                                    .checked(selected.is_some_and(|c| c.value == choice.value))
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |form, cx| {
                                            if let Some(draft) = &mut form.plugins.draft {
                                                draft.set(
                                                    id,
                                                    key,
                                                    Value::String(choice.value.clone()),
                                                );
                                                cx.notify();
                                            }
                                        });
                                    }),
                            );
                        }
                        menu.scrollable(true)
                    }),
            )
            .into_any_element()
    }
}
