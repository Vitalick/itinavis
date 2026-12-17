//! Independent, read-only SQLite query windows. Results stay in the window.
#[path = "../../../sdk/native/sql.rs"]
mod api;
mod query;
#[cfg(test)]
mod tests;

use super::*;
use crate::controls::{Radio, RadioGroup};
use api::{Failure, LIMITS, Table};
use gpui_kit::component::{
    input::{Editor, EditorState, Enter},
    tooltip::Tooltip,
};
use query::Stop;

const SCHEMA: &str = "SELECT type, name, tbl_name, sql\nFROM sqlite_schema\nWHERE type IN ('table', 'view')\nORDER BY type, name;";

struct Console {
    path: Option<PathBuf>,
    sql: Entity<EditorState>,
    limit: usize,
    stop: Option<Stop>,
    table: Option<Table>,
    message: String,
}

impl Drop for Console {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.cancel();
        }
    }
}

impl Workspace {
    pub(super) fn open_sqlite(&self, cx: &mut Context<Self>) {
        let selected = self
            .active_pane(cx)
            .selected_file()
            .filter(|file| {
                !file.source.is_remote()
                    && file
                        .path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| {
                            ["db", "db3", "sqlite", "sqlite3"]
                                .iter()
                                .any(|e| ext.eq_ignore_ascii_case(e))
                        })
            })
            .map(|f| f.path);
        let options = WindowOptions {
            window_min_size: Some(size(px(620.), px(420.))),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("Itinavis · {}", label("sql.title")).into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let open = gpui_kit::open_window(options, cx, move |win, cx| {
            cx.new(|cx| Console::new(selected, win, cx))
        });
        cx.spawn(async move |owner, cx| {
            if let Err(error) = open.await {
                let _ = owner.update(cx, |w, cx| {
                    w.notice = Some(error.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl Console {
    fn new(path: Option<PathBuf>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let sql = cx.new(|cx| EditorState::new(win, cx).default_value(SCHEMA.to_owned()));
        cx.subscribe(&sql, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && view.stop.is_none() {
                view.table = None;
                view.message.clear();
                cx.notify();
            }
        })
        .detach();
        win.focus(&sql.focus_handle(cx), cx);
        Self {
            path,
            sql,
            limit: 0,
            stop: None,
            table: None,
            message: String::new(),
        }
    }

    fn choose(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.stop.is_some() {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("sql.pick").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(mut paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.pop() else {
                return;
            };
            let _ = owner.update_in(cx, |s, win, cx| {
                if s.stop.is_some() {
                    return;
                }
                s.table = None;
                s.message.clear();
                s.path = Some(path);
                win.focus(&s.sql.focus_handle(cx), cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        if self.stop.is_some() {
            return;
        }
        let Some(path) = self.path.clone() else {
            return;
        };
        let sql = self.sql.read(cx).value().to_string();
        let limit = LIMITS[self.limit];
        let stop = Stop::default();
        self.stop = Some(stop.clone());
        self.table = None;
        self.message = label("status.working");
        let task = cx.background_spawn(async move { query::run(&path, &sql, limit, &stop) });
        cx.spawn(async move |owner, cx| {
            let result = task.await;
            let _ = owner.update(cx, |s, cx| {
                s.stop = None;
                match result {
                    Ok(table) => {
                        s.message = format!(
                            "{} {} · {} ms",
                            label("sql.count"),
                            table.rows.len(),
                            table.elapsed.as_millis()
                        );
                        if table.limited {
                            s.message.push_str(&format!(" · {}", label("sql.limited")));
                        }
                        s.table = Some(table);
                    }
                    Err(error) => {
                        s.message = match error {
                            Failure::Unavailable => label("plugins.unavailable"),
                            Failure::File => label("sql.file"),
                            Failure::Cancelled => label("sql.stopped"),
                            Failure::TimedOut => label("sql.timeout"),
                            Failure::OneQuery => label("sql.one"),
                            Failure::Limit => label("sql.limit_error"),
                            Failure::Sql(error) => format!("SQLite · {error}"),
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn line(index: usize, fields: &[String], cx: &App) -> Div {
    div()
        .h_7()
        .flex()
        .items_center()
        .text_sm()
        .when(index.is_multiple_of(2), |row| row.bg(cx.theme().muted))
        .child(
            div()
                .w(rems(3.5))
                .text_right()
                .pr_2()
                .text_color(cx.theme().muted_foreground)
                .child(if index == 0 {
                    "#".to_string()
                } else {
                    index.to_string()
                }),
        )
        .children(fields.iter().enumerate().map(|(i, value)| {
            let value = value.clone();
            div()
                .id(("sql-cell", index * 100 + i))
                .test_support()
                .w(rems(16.))
                .flex_shrink_0()
                .px_2()
                .truncate()
                .child(value.clone())
                .tooltip(move |win, cx| Tooltip::new(value.clone()).build(win, cx))
        }))
}

impl Render for Console {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.stop.is_some();
        let path = self
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| label("sql.no_file"));
        div()
            .size_full()
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .text_sm()
            // Text editors translate the platform shortcut to Enter before
            // raw key events. Keep Ctrl+Enter as an additional Mac binding.
            .capture_action(cx.listener(|s, event: &Enter, _, cx| {
                if event.secondary && !s.sql.read(cx).is_composing() {
                    s.run(cx);
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, win, cx| {
                let mods = event.keystroke.modifiers;
                if event.keystroke.key == "enter"
                    && (mods.control || mods.secondary(cx))
                    && !mods.alt
                    && !s.sql.read(cx).is_composing()
                {
                    s.run(cx);
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("sql-open")
                            .label(label("sql.pick"))
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, win, cx| s.choose(win, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis_middle()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(path),
                    )
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("sql.readonly")),
                    ),
            )
            .child(
                div()
                    .h(rems(9.))
                    .flex_shrink_0()
                    .child(Editor::new(&self.sql).h(relative(1.)).readonly(busy)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("sql-run")
                            .primary()
                            .label(label("sql.run"))
                            .tooltip(itinavis::shortcut("Ctrl+Enter"))
                            .disabled(self.path.is_none() || busy)
                            .on_click(cx.listener(|s, _, _, cx| s.run(cx))),
                    )
                    .child(
                        Button::new("sql-cancel")
                            .label(label("common.cancel"))
                            .disabled(!busy)
                            .on_click(cx.listener(|s, _, _, _| {
                                if let Some(stop) = &s.stop {
                                    stop.cancel();
                                }
                            })),
                    )
                    .child(div().flex_1())
                    .child(label("sql.limit"))
                    .child(
                        RadioGroup::horizontal("sql-rows")
                            .selected_index(Some(self.limit))
                            .children(
                                LIMITS.map(|n| Radio::new(("sql-limit", n)).label(n.to_string())),
                            )
                            .on_change(cx.listener(|s, index: &usize, _, cx| {
                                s.limit = *index;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.message.clone()),
            )
            .when_some(self.table.as_ref(), |body, table| {
                let count = table.rows.len();
                body.child(
                    div()
                        .id("sql-horizontal")
                        .flex_1()
                        .min_h_0()
                        .overflow_x_scroll()
                        .child(
                            div()
                                .w(rems(3.5 + 16. * table.columns.len() as f32))
                                .h_full()
                                .flex()
                                .flex_col()
                                .child(line(0, &table.columns, cx))
                                .child(
                                    uniform_list(
                                        "sql-results",
                                        count,
                                        cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                                            let Some(table) = &s.table else {
                                                return Vec::new();
                                            };
                                            range
                                                .filter_map(|index| {
                                                    table
                                                        .rows
                                                        .get(index)
                                                        .map(|row| line(index + 1, row, cx))
                                                })
                                                .collect::<Vec<_>>()
                                        }),
                                    )
                                    .flex_1()
                                    .min_h_0(),
                                ),
                        ),
                )
            })
    }
}
