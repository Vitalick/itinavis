//! Scheduling order is independent of the operation ID used by notifications.
use super::*;
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_files::transfer::TransferRate;
use itinavis_ui_components::DropdownMenu;

struct Budget(Arc<TransferRate>);
impl Global for Budget {}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Priority {
    High,
    Normal,
    Low,
}

impl Priority {
    fn title(self) -> &'static str {
        match self {
            Self::High => "transfer.queue.high",
            Self::Normal => "transfer.queue.normal",
            Self::Low => "transfer.queue.low",
        }
    }
}

impl Transfers {
    pub(super) fn ordered(&self) -> Vec<&Operation> {
        let mut jobs = self.jobs.iter().collect::<Vec<_>>();
        jobs.sort_by_key(|j| match j.state {
            Status::Queued(_) => (0, j.priority, j.rank),
            Status::Running => (1, Priority::Normal, usize::MAX - j.id),
            _ => (2, Priority::Normal, usize::MAX - j.id),
        });
        jobs
    }

    pub(super) fn set_priority(&mut self, id: usize, priority: Priority) {
        if let Some(job) = self
            .jobs
            .iter_mut()
            .find(|job| job.id == id && matches!(job.state, Status::Queued(_)))
        {
            job.priority = priority;
        }
    }

    fn reorder(&mut self, id: usize, other: usize) {
        let queued = |id| {
            self.jobs
                .iter()
                .position(|j| j.id == id && matches!(j.state, Status::Queued(_)))
        };
        let (Some(a), Some(b)) = (queued(id), queued(other)) else {
            return;
        };
        if self.jobs[a].priority != self.jobs[b].priority {
            return;
        }
        let rank = self.jobs[a].rank;
        self.jobs[a].rank = self.jobs[b].rank;
        self.jobs[b].rank = rank;
    }
}

impl Workspace {
    fn budget(&self, cx: &mut App) -> Arc<TransferRate> {
        if let Some(shared) = cx.try_global::<Budget>() {
            return shared.0.clone();
        }
        let rate = Arc::new(TransferRate::new(self.settings.transfer.rate_kib));
        cx.set_global(Budget(rate.clone()));
        rate
    }

    pub(super) fn transfer_progress(&self, cx: &mut App) -> Arc<CopyProgress> {
        Arc::new(CopyProgress::with_rate(self.budget(cx)))
    }

    pub(crate) fn set_transfer_rate(&mut self, kib: u32, cx: &mut Context<Self>) {
        self.budget(cx).set_kib_per_second(kib);
        self.settings.transfer.rate_kib = kib;
        for other in Self::other_workspaces(cx) {
            other.update(cx, |peer, cx| {
                peer.settings.transfer.rate_kib = kib;
                cx.notify();
            });
        }
        cx.notify();
    }

    pub(super) fn rate_button(&self, cx: &Context<Self>) -> Button {
        let kib = self.settings.transfer.rate_kib;
        let caption = if kib == 0 {
            label("transfer.speed.unlimited")
        } else {
            format!(
                "{}{}",
                format_size(u64::from(kib) * 1024, false),
                label("transfer.queue.rate")
            )
        };
        Button::new("tx-rate-limit")
            .small()
            .ghost()
            .label(caption)
            .tooltip(label("transfer.speed.title"))
            .on_click(cx.listener(|w, _, win, cx| w.speed_dialog(win, cx)))
    }

    fn speed_dialog(&self, win: &mut Window, cx: &mut Context<Self>) {
        let value = self.settings.transfer.rate_kib.to_string();
        let state = cx.new(|cx| InputState::new(win, cx).default_value(value));
        let owner = cx.weak_entity();
        let focus = state.clone();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let state = state.clone();
            dialog
                .confirm()
                .title(label("transfer.speed.title"))
                .footer(commands::buttons("common.apply"))
                .child(label("transfer.speed.prompt"))
                .child(
                    Input::new(&state)
                        .id("tx-kib-per-second")
                        .aria_label(label("transfer.speed.title")),
                )
                .on_ok(move |_, _, cx| {
                    let Ok(kib) = state.read(cx).value().trim().parse::<u32>() else {
                        return false;
                    };
                    let _ = owner.update(cx, |w, cx| {
                        w.set_transfer_rate(kib, cx);
                        w.save_settings(cx);
                    });
                    true
                })
        });
        win.on_next_frame(move |win, cx| {
            focus.update(cx, |s, cx| {
                s.focus(win, cx);
                s.select_all(win, cx);
            })
        });
    }

    pub(super) fn queue_actions(
        &self,
        job: &Operation,
        index: usize,
        ordered: &[&Operation],
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let id = job.id;
        let owner = cx.weak_entity();
        let priority = Button::new(("tx-priority", id))
            .xsmall()
            .ghost()
            .dropdown_caret(true)
            .label(label(job.priority.title()))
            .tooltip(label("transfer.queue.priority"))
            .dropdown_menu(move |mut menu, _, _| {
                for priority in [Priority::High, Priority::Normal, Priority::Low] {
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(label(priority.title())).on_click(
                        move |_, win, cx| {
                            let _ = owner.update(cx, |w, cx| {
                                w.transfers.set_priority(id, priority);
                                w.schedule_transfers(win, cx);
                            });
                        },
                    ));
                }
                menu
            });
        let arrow = |up| {
            let neighbor = if up {
                index.checked_sub(1)
            } else {
                Some(index + 1)
            };
            let target = neighbor
                .and_then(|n| ordered.get(n))
                .filter(|j| matches!(j.state, Status::Queued(_)) && j.priority == job.priority)
                .map(|j| j.id);
            let name = if up {
                "transfer.queue.earlier"
            } else {
                "transfer.queue.later"
            };
            Button::new((name, id))
                .xsmall()
                .ghost()
                .accessibility_label(label(name))
                .tooltip(label(name))
                .icon(if up {
                    IconName::ArrowUp
                } else {
                    IconName::ArrowDown
                })
                .disabled(target.is_none())
                .on_click(cx.listener(move |w, _, win, cx| {
                    if let Some(other) = target {
                        w.transfers.reorder(id, other);
                        w.schedule_transfers(win, cx);
                    }
                }))
        };
        div()
            .flex()
            .items_center()
            .child(priority)
            .child(arrow(true))
            .child(arrow(false))
    }
}
