use super::*;
use gpui_kit::component::input::InputState;
use itinavis_analysis::search::{Index, Query};
use itinavis_ui_components::Input;
const PAGE: usize = 6;
const KEYS: [&str; 7] = [
    "filter.name_part",
    "snapshot.path",
    "snapshot.ext",
    "filter.min_bytes",
    "snapshot.max",
    "snapshot.since",
    "snapshot.before",
];

struct Search<T: TileHost> {
    owner: WeakEntity<T>,
    root: usize,
    report: Arc<Report>,
    index: Option<Arc<Index>>,
    fields: [Entity<InputState>; 7],
    ids: Vec<usize>,
    page: usize,
    scan: Scan,
    busy: bool,
    error: Option<String>,
}

impl<T: TileHost> Drop for Search<T> {
    fn drop(&mut self) {
        self.scan.cancel()
    }
}

pub(super) fn snapshot_search<T: TileHost>(host: &T, win: &mut Window, cx: &mut Context<T>) {
    if !crate::ActivityKind::Search.enabled() {
        return;
    }
    let Some(map) = host.map() else { return };
    let root = map.root;
    let owner = cx.weak_entity();
    let report = map.report.clone();
    let fields = KEYS.map(|key| cx.new(|cx| InputState::new(win, cx).placeholder(label(key))));
    let focus = fields[0].clone();
    let form = cx.new(|cx| {
        let mut s = Search {
            owner,
            root,
            report,
            index: None,
            fields,
            ids: vec![],
            page: 0,
            scan: Scan::default(),
            busy: false,
            error: None,
        };
        s.run(cx);
        s
    });
    win.open_dialog(cx, move |d, win, _| {
        d.title(label("snapshot.search"))
            .w((win.viewport_size().width - px(36.)).min(px(650.)))
            .child(form.clone())
    });
    win.on_next_frame(move |win, cx| focus.update(cx, |field, cx| field.focus(win, cx)));
}

impl<T: TileHost> Search<T> {
    fn query(&self, cx: &App) -> Option<Query> {
        let [name, path, extension, min, max, since, before] = self
            .fields
            .each_ref()
            .map(|f| f.read(cx).value().trim().to_owned());
        let number = |s: &str| {
            if s.is_empty() {
                Some(None)
            } else {
                s.parse::<u64>().ok().map(Some)
            }
        };
        let date = |s: &str| {
            if s.is_empty() {
                return Some(None);
            }
            let day = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)?;
            Some(Some(std::time::SystemTime::from(day.and_utc())))
        };
        let q = Query {
            name,
            path,
            extension,
            min_bytes: number(&min)?,
            max_bytes: number(&max)?,
            modified_since: date(&since)?,
            modified_before: date(&before)?,
            kind: None,
        };
        if q.min_bytes.zip(q.max_bytes).is_some_and(|(a, b)| a > b)
            || q.modified_since
                .zip(q.modified_before)
                .is_some_and(|(a, b)| a >= b)
        {
            return None;
        }
        Some(q)
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        let Some(q) = self.query(cx) else {
            self.error = Some(label("snapshot.invalid"));
            cx.notify();
            return;
        };
        self.scan.cancel();
        self.scan = Scan::default();
        self.busy = true;
        self.error = None;
        let scan = self.scan.clone();
        let report = self.report.clone();
        let root = self.root;
        let index = self.index.clone();
        let job = cx.background_spawn(async move {
            let index = match index {
                Some(index) => index,
                None => Arc::new(Index::build(report, root, &scan)?),
            };
            let ids = index.search(&q, &scan)?;
            Ok::<_, std::io::Error>((index, ids))
        });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok((index, ids)) => {
                        s.index = Some(index);
                        s.ids = ids;
                        s.page = 0;
                    }
                    Err(e) => s.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl<T: TileHost> Render for Search<T> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = |i: usize| {
            div().flex_1().min_w_0().child(
                Input::new(&self.fields[i])
                    .cleanable(true)
                    .id(KEYS[i])
                    .aria_label(label(KEYS[i]))
                    .small(),
            )
        };
        let count = self.ids.len();
        let pages = count.div_ceil(PAGE).max(1);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_sm()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(field(0))
                    .child(field(1))
                    .child(field(2)),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(field(3))
                    .child(field(4))
                    .child(field(5))
                    .child(field(6)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("snapshot-run")
                            .primary()
                            .small()
                            .label(label("common.find"))
                            .disabled(self.busy)
                            .loading(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.run(cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(format!("{count} · {}/{pages}", self.page + 1)),
                    )
                    .when(!self.report.nodes[self.root].complete, |d| {
                        d.child(label("usage.partial"))
                    })
                    .child(
                        Button::new("snapshot-prev")
                            .small()
                            .label("‹")
                            .disabled(self.page == 0)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.page = s.page.saturating_sub(1);
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("snapshot-next")
                            .small()
                            .label("›")
                            .disabled(self.page + 1 >= pages)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.page = (s.page + 1).min(pages - 1);
                                cx.notify()
                            })),
                    ),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .children(
                self.ids
                    .iter()
                    .skip(self.page * PAGE)
                    .take(PAGE)
                    .map(|&id| {
                        let node = &self.report.nodes[id];
                        let path = self
                            .report
                            .path_below(self.root, id)
                            .to_string_lossy()
                            .to_string();
                        let bytes = format_size(node.bytes, true);
                        div()
                            .id(("result", id))
                            .test_support()
                            .role(Role::Button)
                            .aria_label(path.clone())
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_1()
                            .cursor_pointer()
                            .map(|d| {
                                itinavis_ui_components::motion::hover_fill(
                                    d,
                                    Some(cx.theme().muted),
                                )
                            })
                            .child(div().min_w_0().flex_1().truncate().child(path))
                            .child(bytes)
                            .on_click(cx.listener(move |s, _, win, cx| {
                                let opened = s
                                    .owner
                                    .update(cx, |host, cx| {
                                        host.map().is_some_and(|m| {
                                            m.root == s.root && Arc::ptr_eq(&s.report, &m.report)
                                        }) && host.show_result(id, cx)
                                    })
                                    .unwrap_or(false);
                                if opened {
                                    win.close_dialog(cx)
                                } else {
                                    s.error = Some(label("usage.map.changed"));
                                    cx.notify()
                                }
                            }))
                    }),
            )
    }
}
