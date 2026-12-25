//! Retain folder identities across collapsing and filtering. The plan owns
//! selection, including descendants which currently have no rendered row.
use super::*;
use gpui_kit::{
    Div, InteractiveElement, Role, Stateful, StatefulInteractiveElement, TestSupportExt, assets,
    component::{
        Icon,
        scroll::{Scrollbar, ScrollbarMode},
    },
    uniform_list,
};
use std::collections::BTreeMap;

#[derive(Default)]
struct Branch {
    name: String,
    nested: BTreeMap<String, usize>,
    sessions: Vec<usize>,
    descendants: Vec<usize>,
    expanded: bool,
    issues_collapsed: bool,
}

impl Branch {
    fn open(&self, issues: bool) -> bool {
        if issues {
            !self.issues_collapsed
        } else {
            self.expanded
        }
    }
}

pub(super) struct Tree(Vec<Branch>);

#[derive(Clone, Copy)]
enum Row {
    Folder(usize),
    Session(usize),
}

impl Tree {
    pub(super) fn new(rows: &[Choice]) -> Self {
        let mut branches = vec![Branch::default()];
        for (i, row) in rows.iter().enumerate() {
            let mut id = 0;
            for name in row.group.split('/').filter(|n| !n.is_empty()) {
                id = if let Some(&next) = branches[id].nested.get(name) {
                    next
                } else {
                    let next = branches.len();
                    branches[id].nested.insert(name.to_owned(), next);
                    branches.push(Branch {
                        name: name.to_owned(),
                        ..Default::default()
                    });
                    next
                };
                branches[id].descendants.push(i);
            }
            branches[id].sessions.push(i);
        }
        Self(branches)
    }

    fn visible(&self, rows: &[Choice], issues: bool) -> Vec<(Row, usize)> {
        let mut out = vec![];
        self.flatten(0, 0, rows, issues, &mut out);
        out
    }

    fn flatten(
        &self,
        id: usize,
        level: usize,
        rows: &[Choice],
        issues: bool,
        out: &mut Vec<(Row, usize)>,
    ) {
        let branch = &self.0[id];
        for &sub in branch.nested.values() {
            let item = &self.0[sub];
            if issues && !item.descendants.iter().any(|&i| rows[i].reason.is_some()) {
                continue;
            }
            out.push((Row::Folder(sub), level));
            if item.open(issues) {
                self.flatten(sub, level + 1, rows, issues, out);
            }
        }
        for &i in &branch.sessions {
            if !issues || rows[i].reason.is_some() {
                out.push((Row::Session(i), level));
            }
        }
    }
}

impl Preview {
    fn branch_row(&self, id: usize, level: usize, cx: &Context<Self>) -> Stateful<Div> {
        let group = &self.tree.0[id];
        let open = group.open(self.issues_only);
        let visible = group
            .descendants
            .iter()
            .map(|&i| &self.plan.rows[i])
            .filter(|row| !self.issues_only || row.reason.is_some());
        let count = visible.clone().count();
        let issues = visible.clone().filter(|row| row.reason.is_some()).count();
        let selectable = visible.clone().filter(|row| row.selectable()).count();
        let selected = visible.filter(|row| row.checked).count();
        let summary = format!("{selected}/{count}");
        self.line(("legacy-folder", id), level, cx)
            .aria_label(group.name.clone())
            .aria_expanded(open)
            .child(
                Checkbox::new(("legacy-check-group", id))
                    .accessibility_label(group.name.clone())
                    .disabled(selectable == 0)
                    .mixed(selected > 0 && selected < selectable)
                    .checked(selectable > 0 && selected == selectable)
                    .on_change(cx.listener(move |v, on, _, cx| {
                        for &idx in &v.tree.0[id].descendants {
                            let row = &mut v.plan.rows[idx];
                            if row.in_scope(v.issues_only) {
                                row.checked = *on;
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .pl(rems(level.min(10) as f32 * 0.9))
                    .child(
                        Button::new(("legacy-group", id))
                            .small()
                            .ghost()
                            .w_full()
                            .aria_expanded(open)
                            .accessibility_label(group.name.clone())
                            .icon(if open {
                                assets::IconName::ChevronDown
                            } else {
                                assets::IconName::ChevronRight
                            })
                            .child(
                                Icon::new(assets::IconName::Folder)
                                    .small()
                                    .text_color(cx.theme().link),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .child(group.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(summary),
                            )
                            .when(issues > 0, |d| {
                                d.child(
                                    div().text_xs().text_color(cx.theme().danger).child(format!(
                                        "{} {issues}",
                                        label("legacy.review.problems")
                                    )),
                                )
                            })
                            .on_click(cx.listener(move |v, _, _, cx| {
                                let branch = &mut v.tree.0[id];
                                if v.issues_only {
                                    branch.issues_collapsed = !branch.issues_collapsed;
                                } else {
                                    branch.expanded = !branch.expanded;
                                }
                                cx.notify();
                            })),
                    ),
            )
    }

    fn line(&self, key: (&'static str, usize), level: usize, _cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(key)
            .role(Role::TreeItem)
            .aria_level(level + 1)
            .flex()
            .w_full()
            .h(rems(2.))
            .items_center()
            .gap_1()
            .pl_2()
            .pr_4()
    }

    fn session_row(&self, i: usize, level: usize, cx: &Context<Self>) -> Stateful<Div> {
        let row = &self.plan.rows[i];
        let detail = if let Some(reason) = row.issue_label() {
            reason
        } else {
            row.effective()
                .as_ref()
                .map(Profile::caption)
                .unwrap_or_default()
        };
        self.line(("legacy-session", i), level, cx)
            .aria_label(row.name.clone())
            .aria_selected(row.checked)
            .child(
                Checkbox::new(("legacy", i))
                    .accessibility_label(row.title.clone())
                    .disabled(!row.selectable())
                    .checked(row.checked)
                    .on_change(cx.listener(move |p, on, _, cx| {
                        p.plan.rows[i].checked = *on;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .pl(rems(level.min(10) as f32 * 0.9 + 1.5))
                    .truncate()
                    .child(if row.report.omitted.is_empty() {
                        row.name.clone()
                    } else {
                        format!("{} · −{}", row.name, row.report.omitted.len())
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .w(rems(5.))
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(row.protocol.clone()),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_xs()
                    .text_color(if row.reason.is_some() {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(detail),
            )
            .when(self.plan.xml, |d| {
                d.child(
                    Button::new(("legacy-details", i))
                        .xsmall()
                        .ghost()
                        .label(label("legacy.review.title"))
                        .on_click(cx.listener(move |v, _, win, cx| v.review(i, win, cx))),
                )
            })
    }

    pub(super) fn tree_view(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let rows = self.tree.visible(&self.plan.rows, self.issues_only);
        div()
            .id("legacy-tree")
            .test_support()
            .role(Role::Tree)
            .aria_label(label("legacy.tree"))
            .min_h_0()
            .flex_1()
            .relative()
            .overflow_hidden()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_md()
            .bg(cx.theme().background)
            .when(rows.is_empty(), |d| {
                d.flex()
                    .justify_center()
                    .items_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("legacy.review.no_issues"))
            })
            .when(!rows.is_empty(), |d| {
                d.child(
                    uniform_list(
                        "legacy-rows",
                        rows.len(),
                        cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|index| match rows[index] {
                                    (Row::Folder(id), depth) => p.branch_row(id, depth, cx),
                                    (Row::Session(i), depth) => p.session_row(i, depth, cx),
                                })
                                .map(|row| {
                                    itinavis_ui_components::motion::hover_fill(
                                        row,
                                        Some(cx.theme().list_hover),
                                    )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.scroll)
                    .size_full(),
                )
                .child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&self.scroll)
                            .mode(ScrollbarMode::Always)
                            .viewport_from_layout(),
                    ),
                )
            })
    }
}
