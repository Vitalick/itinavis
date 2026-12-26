//! A pane crosses a window boundary as a unit. Only the slots travel:
//! layout positions and ids belong to each window.
use super::*;

enum PaneDrop {
    Moved,
    Swapped(PaneContents),
}

struct PaneContents {
    tabs: Vec<(TabId, FileSlot)>,
    active: TabId,
    marked: std::collections::BTreeSet<TabId>,
    anchor: Option<TabId>,
}

impl Workspace {
    pub(super) fn movable_pane(&mut self, group: PaneId, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.groups.get(&group) else {
            return false;
        };
        let tabs = pane.tabs.clone();
        !tabs.is_empty() && tabs.iter().all(|&id| self.can_detach(id, &tabs, cx))
    }

    fn take_pane(&mut self, group: PaneId) -> PaneContents {
        self.dismiss_preview();
        self.solo = false;
        self.divider = None;
        let pane = self.groups.get_mut(&group).unwrap();
        self.recent.retain(|id| !pane.tabs.contains(id));
        let tabs = std::mem::take(&mut pane.tabs)
            .into_iter()
            .map(|id| (id, self.files.remove(&id).unwrap()))
            .collect();
        PaneContents {
            tabs,
            active: pane.active,
            marked: std::mem::take(&mut pane.marked),
            anchor: pane.anchor.take(),
        }
    }

    fn adopt_pane_tabs(
        &mut self,
        pane: PaneContents,
        mut landing: Option<Landing>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.solo = false;
        self.divider = None;
        let mut active = None;
        let mut marked = std::collections::BTreeSet::new();
        let mut anchor = None;
        for (old, slot) in pane.tabs {
            // Reuse the tab adoption path for subscriptions, commands and live shells.
            self.attach_tab(slot, landing, win, cx);
            let id = self.active;
            if old == pane.active {
                active = Some(id);
            }
            if pane.marked.contains(&old) {
                marked.insert(id);
            }
            if pane.anchor == Some(old) {
                anchor = Some(id);
            }
            landing = Some(Landing::append(self.group(id)));
        }
        let active = active.expect("a transferred pane has an active tab");
        let group = self.group(active);
        let dest = self.groups.get_mut(&group).unwrap();
        dest.marked = marked;
        dest.anchor = anchor;
        self.select_tab(active, win, cx);
    }

    pub(in crate::tabs) fn transfer_pane_to_window(
        &mut self,
        group: PaneId,
        target: &Target,
        landing: Option<Landing>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(destination) = target.owner.upgrade() else {
            return;
        };
        if destination.entity_id() == cx.entity_id() || !self.movable_pane(group, cx) {
            return;
        }
        let moving = self.groups[&group].tabs.clone();
        let result = target.handle.update(cx, |_, other, cx| {
            if other.has_active_dialog(cx) {
                return None;
            }
            destination.update(cx, |w, cx| {
                // Check both sides before removing any slot. A stale hit or a
                // terminal shared with a pane staying behind cancels the drop.
                let swap = match landing {
                    None if w.files.is_empty() => PaneDrop::Moved,
                    Some(to) if !w.expanded && w.groups.contains_key(&to.group) => {
                        if to.placement == Placement::Center {
                            if !w.movable_pane(to.group, cx) {
                                return None;
                            }
                            PaneDrop::Swapped(w.take_pane(to.group))
                        } else {
                            PaneDrop::Moved
                        }
                    }
                    _ => return None,
                };
                w.adopt_pane_tabs(self.take_pane(group), landing, other, cx);
                Some(swap)
            })
        });
        match result {
            Ok(Some(PaneDrop::Swapped(back))) => {
                self.adopt_pane_tabs(back, Some(Landing::append(group)), win, cx);
                let _ = target
                    .handle
                    .update(cx, |_, other, _| other.activate_window());
            }
            Ok(Some(PaneDrop::Moved)) => {
                self.finish_tab_transfer(group, &moving, target, &destination, win, cx)
            }
            _ => {}
        }
    }
}
