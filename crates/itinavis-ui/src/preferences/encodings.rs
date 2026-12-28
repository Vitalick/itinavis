use super::*;
use crate::{
    controls::Checkbox,
    terminal::encoding::{self, Encoding},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TerminalPage {
    Profiles,
    Encodings,
    Behavior,
}

pub(super) fn name_filter(query: &str) -> Option<&str> {
    (!query.is_empty()
        && Encoding::ALL
            .iter()
            .any(|id| id.name().to_lowercase().contains(query)))
    .then_some(query)
}

impl Preferences {
    pub(super) fn encodings(&self, filter: Option<&str>, cx: &Context<Self>) -> Div {
        let options = &self.draft.terminal_encodings;
        let entries = Encoding::ALL
            .iter()
            .filter(|id| filter.is_none_or(|query| id.name().to_lowercase().contains(query)))
            .enumerate()
            .map(|(i, &id)| {
                let row = div()
                    .py_1()
                    .px_3()
                    .when(i % 2 == 0, |d| d.bg(cx.theme().group_box))
                    .child(
                        Checkbox::new(id.name())
                            .label(id.name())
                            .checked(options.contains(&id))
                            .on_change(cx.listener(move |p, enabled, _, cx| {
                                if *enabled {
                                    p.draft.terminal_encodings.insert(id);
                                } else {
                                    p.draft.terminal_encodings.remove(&id);
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element();
                if filter.is_some() {
                    Self::highlight_setting(row, id.name(), cx)
                } else {
                    row
                }
            });
        let actions = [
            "terminal.encoding.all",
            "terminal.encoding.none",
            "terminal.encoding.reset",
        ];
        div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .text_sm()
            .child(label("terminal.encoding.hint"))
            .child(
                div()
                    .id("terminal-encodings")
                    .flex_1()
                    .min_h_0()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().table_row_border)
                    .overflow_y_scrollbar()
                    .children(entries),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(actions.map(|key| {
                        Button::new(key)
                            .small()
                            .label(label(key))
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.draft.terminal_encodings = if key == actions[0] {
                                    Encoding::ALL.iter().copied().collect()
                                } else if key == actions[1] {
                                    Default::default()
                                } else {
                                    encoding::defaults()
                                };
                                cx.notify();
                            }))
                    })),
            )
    }
}
