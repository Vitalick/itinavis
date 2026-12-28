//! Capture the sessions shown in the group picker. A reconnect or a tab
//! transfer while the dialog is open requires a fresh selection.
use super::*;
use crate::controls::Checkbox;

impl Library {
    pub(super) fn choose_command_groups(
        &mut self,
        key: &CommandKey,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace) = self.owner.upgrade() else {
            return;
        };
        let w = workspace.read(cx);
        let order = w.tab_pane_order();
        let targets = w.recipients(w.current_recipient(cx), cx);
        let original = std::rc::Rc::new(
            targets
                .iter()
                .map(|r| (r.group, r.identity()))
                .collect::<Vec<_>>(),
        );
        let groups = cx.new(|_| BTreeSet::new());
        let owner = cx.weak_entity();
        let key = key.clone();
        let command = if key.imported {
            &self.imported
        } else {
            &self.saved
        }
        .get(&key.name)
        .cloned();
        win.open_alert_dialog(cx, move |dialog, win, cx| {
            let mut list = div()
                .id("snippet.groups")
                .max_h(win.viewport_size().height * 0.5)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2();
            for members in targets.chunk_by(|a, b| a.group == b.group) {
                let group = members[0].group;
                let Some(index) = order.iter().position(|id| *id == group) else {
                    continue;
                };
                let names = members
                    .iter()
                    .map(|r| r.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let heading = format!("{} {} · {names}", label("command.dispatch.pane"), index + 1);
                let groups = groups.clone();
                list = list.child(
                    Checkbox::new(("snippet.group", group))
                        .label(heading)
                        .checked(groups.read(cx).contains(&group))
                        .on_change(move |on, win, cx| {
                            groups.update(cx, |selected, _| {
                                if *on {
                                    selected.insert(group);
                                } else {
                                    selected.remove(&group);
                                }
                            });
                            win.refresh();
                        }),
                );
            }
            let owner = owner.clone();
            let groups = groups.clone();
            let key = key.clone();
            let command = command.clone();
            let original = original.clone();
            dialog
                .confirm()
                .title(label("snippet.send_groups"))
                .child(list)
                .footer(commands::buttons("command.dispatch.submit"))
                .on_ok(move |_, win, cx| {
                    let groups = groups.read(cx).clone();
                    if groups.is_empty() {
                        return false;
                    }
                    let owner = owner.clone();
                    let key = key.clone();
                    let command = command.clone();
                    let original = original.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            let Some(workspace) = s.owner.upgrade() else {
                                return;
                            };
                            let w = workspace.read(cx);
                            let unchanged = w
                                .recipients(w.current_recipient(cx), cx)
                                .iter()
                                .map(|r| (r.group, r.identity()))
                                .eq(original.iter().copied());
                            let current = if key.imported { &s.imported } else { &s.saved };
                            if !unchanged || current.get(&key.name) != command.as_ref() {
                                s.status = Some("snippet.cannot_run");
                                cx.notify();
                                return;
                            }
                            s.choose(key, win, cx);
                            s.use_selected(SavedAction::Groups(groups), win, cx);
                        });
                    });
                    true
                })
        });
    }
}
