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
    entries: Vec<usize>,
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
    Entry(usize),
}

impl Tree {
    pub(super) fn new<'a>(groups: impl Iterator<Item = &'a str>) -> Self {
        let mut branches = vec![Branch::default()];
        for (i, group) in groups.enumerate() {
            let mut id = 0;
            for name in group.split('/').filter(|n| !n.is_empty()) {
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
            branches[id].entries.push(i);
        }
        Self(branches)
    }

    fn visible(&self, preview: &LegacyImportPreview) -> Vec<(Row, usize)> {
        let mut out = vec![];
        self.flatten(0, 0, preview, &mut out);
        out
    }

    fn flatten(
        &self,
        id: usize,
        level: usize,
        preview: &LegacyImportPreview,
        out: &mut Vec<(Row, usize)>,
    ) {
        let branch = &self.0[id];
        let issues = preview.issues_only;
        let has_issue = |i| preview.section.entry(i).state(&preview.plan).issue;
        for &sub in branch.nested.values() {
            let item = &self.0[sub];
            if issues && !item.descendants.iter().any(|&i| has_issue(i)) {
                continue;
            }
            out.push((Row::Folder(sub), level));
            if item.open(issues) {
                self.flatten(sub, level + 1, preview, out);
            }
        }
        for &i in &branch.entries {
            if !issues || has_issue(i) {
                out.push((Row::Entry(i), level));
            }
        }
    }
}

impl LegacyImportPreview {
    fn active_tree(&self) -> &Tree {
        match self.section {
            Section::Servers => &self.tree,
            Section::Commands => &self.command_tree,
        }
    }

    fn branch_row(&self, id: usize, level: usize, cx: &Context<Self>) -> Stateful<Div> {
        let group = &self.active_tree().0[id];
        let open = group.open(self.issues_only);
        let visible = group
            .descendants
            .iter()
            .map(|&i| self.section.entry(i).state(&self.plan))
            .filter(|row| !self.issues_only || row.issue);
        let count = visible.clone().count();
        let issues = visible.clone().filter(|row| row.issue).count();
        let selectable = visible.clone().filter(|row| row.selectable).count();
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
                        let descendants = v.active_tree().0[id].descendants.clone();
                        let section = v.section;
                        v.mark_entries(
                            descendants.into_iter().map(|i| section.entry(i)),
                            v.issues_only,
                            *on,
                            cx,
                        );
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
                                let branch = match v.section {
                                    Section::Servers => &mut v.tree.0[id],
                                    Section::Commands => &mut v.command_tree.0[id],
                                };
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
                        p.mark_entries([Entry::Server(i)], false, *on, cx);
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
                    .text_color(if row.has_issue() {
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

    fn command_row(&self, i: usize, level: usize, cx: &Context<Self>) -> Stateful<Div> {
        let command = &self.plan.commands[i];
        self.line(("legacy-command", i), level, cx)
            .aria_label(command.path())
            .aria_selected(command.checked)
            .child(
                Checkbox::new(("legacy-check-command", i))
                    .accessibility_label(command.path())
                    .disabled(!command.selectable())
                    .checked(command.checked)
                    .on_change(cx.listener(move |p, on, _, cx| {
                        p.mark_entries([Entry::Command(i)], false, *on, cx);
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .pl(rems(level.min(10) as f32 * 0.9 + 1.5))
                    .truncate()
                    .child(command.name.clone()),
            )
            .when_some(command.reason, |d, key| {
                d.child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_xs()
                        .text_color(if command.selectable() {
                            cx.theme().danger
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(label(key)),
                )
            })
            .child(
                Button::new(("legacy-command-details", i))
                    .xsmall()
                    .ghost()
                    .label(label("legacy.review.title"))
                    .on_click(cx.listener(move |v, _, win, cx| v.review_command(i, win, cx))),
            )
    }

    pub(super) fn tree_view(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let rows = self.active_tree().visible(self);
        div()
            .id("legacy-tree")
            .test_support()
            .role(Role::Tree)
            .aria_label(label(match self.section {
                Section::Servers => "legacy.tree",
                Section::Commands => "legacy.xml.commands",
            }))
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
                        match self.section {
                            Section::Servers => "legacy-rows",
                            Section::Commands => "legacy-command-rows",
                        },
                        rows.len(),
                        cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|index| match rows[index] {
                                    (Row::Folder(id), depth) => p.branch_row(id, depth, cx),
                                    (Row::Entry(i), depth) => match p.section {
                                        Section::Servers => p.session_row(i, depth, cx),
                                        Section::Commands => p.command_row(i, depth, cx),
                                    },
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
