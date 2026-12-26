//! The floating preview is purely visual. Keep real tabs and sessions in place until drop.
use super::*;

pub(super) enum DragPreview {
    Pane {
        owner: WeakEntity<Workspace>,
        group: PaneId,
        title: String,
        icons: Vec<assets::IconName>,
    },
    Tabs {
        owner: WeakEntity<Workspace>,
        group: PaneId,
        grabbed: TabId,
        offset: Point<Pixels>,
        bounds: Bounds<Pixels>,
    },
}

pub(super) fn pane_miniature(
    title: &str,
    icons: &[assets::IconName],
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .id("pane-drag-preview")
        .test_support()
        .aria_label(title.to_owned())
        .flex()
        .flex_col()
        .rounded_md()
        .shadow_md()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().tab_bar)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .gap_1()
                .px_1()
                .pt_1()
                .children(icons.iter().enumerate().map(|(i, icon)| {
                    div()
                        .w_7()
                        .h_4()
                        .flex()
                        .justify_center()
                        .items_center()
                        .rounded_t_sm()
                        .bg(if i == 0 {
                            cx.theme().background
                        } else {
                            cx.theme().tab
                        })
                        .child(Icon::new(*icon).xsmall())
                })),
        )
        .child(
            div()
                .px_2()
                .py_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .bg(cx.theme().background)
                .child(title.to_owned()),
        )
}

impl DragPreview {
    pub(super) fn pane(owner: &Entity<Workspace>, group: PaneId, number: usize, cx: &App) -> Self {
        let w = owner.read(cx);
        let icons = w.groups[&group]
            .tabs
            .iter()
            .take(3)
            .map(|id| {
                let slot = &w.files[id];
                if slot.terminal_tab {
                    assets::IconName::SquareTerminal
                } else if slot.pane.read(cx).is_analysis() {
                    assets::IconName::ChartPie
                } else {
                    assets::IconName::Folder
                }
            })
            .collect();
        Self::Pane {
            owner: owner.downgrade(),
            group,
            title: format!("{} {number}", label("command.dispatch.pane")),
            icons,
        }
    }

    pub(super) fn render(
        &self,
        pointer: Point<Pixels>,
        foreign: Option<ForeignTarget>,
        win: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let drag = cx.global::<DockDrag>();
        let (position, preview) = match self {
            Self::Pane { title, icons, .. } => {
                let miniature = pane_miniature(title, icons, cx);
                (
                    pointer + point(px(7.), px(7.)),
                    miniature.into_any_element(),
                )
            }
            Self::Tabs {
                owner,
                group,
                grabbed,
                offset,
                bounds,
            } => {
                // A different strip already renders a full preview at its insertion slot.
                if foreign.is_none() && drag.over.get().is_some_and(|(other, _)| other != *group) {
                    return None;
                }
                let count = drag.moving.len();
                let rem = win.rem_size();
                let available = (win.viewport_size().width - px(16.)).max(px(1.));
                let limit = ((available - rem * 3.) / (rem * FIXED_WIDTH + TAB_GAP))
                    .floor()
                    .clamp(1., 3.) as usize;
                let first = drag
                    .moving
                    .iter()
                    .position(|id| id == grabbed)?
                    .saturating_sub(limit - 1);
                let visible = &drag.moving[first..(first + limit).min(count)];
                let index = visible.iter().position(|id| id == grabbed)?;
                let room = (available
                    - TAB_GAP * (visible.len() - 1) as f32
                    - if count > limit { rem * 3. } else { px(0.) })
                    / visible.len() as f32;
                // Keep the grab point relative to the title even if its compact
                // source slot has to expand to fit the icon and full protocol.
                let workspace = owner.upgrade()?;
                let w = workspace.read(cx);
                w.groups.get(group)?;
                let mut width = bounds.size.width.max(rem * FIXED_WIDTH);
                for &id in visible {
                    w.files.get(&id)?;
                    let full =
                        w.full_tab_width(id, win, cx) + if count > 1 { rem * 1.5 } else { px(0.) };
                    width = width.max(full.min(rem * 20.));
                }
                let width = width.min(room.max(px(1.)));
                let x = width * (offset.x / bounds.size.width.max(px(1.))).clamp(0., 1.);
                let y = offset.y.clamp(px(0.), win.rem_size() * 1.875);
                let mut position = pointer - point(x + (width + TAB_GAP) * index as f32, y);
                let strip = match foreign {
                    Some(t) => (t.area.size.width == windows::INSERTION_WIDTH).then_some(t.area),
                    None => (pointer.y >= bounds.top() - px(6.)
                        && pointer.y <= bounds.bottom() + px(6.))
                    .then_some(*bounds),
                };
                let visible = visible.to_vec();
                let preview = workspace.update(cx, |w, cx| {
                    let layout = if let Some(strip) = strip {
                        position.y = if w.settings.tab_bar.bottom {
                            strip.top()
                        } else {
                            strip.bottom() - win.rem_size() * 1.875
                        };
                        TabLayout::Floating
                    } else {
                        TabLayout::Detached
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap(TAB_GAP)
                        .children(visible.iter().map(|&id| {
                            let view = TabView {
                                width,
                                slot_width: Some(width),
                                available_width: width,
                                dx: px(0.),
                                preview: true,
                                vacated: false,
                                marked: count > 1 || w.groups[group].marked.contains(&id),
                                selected: true,
                                focused: id == *grabbed,
                                lift: 1.,
                            };
                            w.render_tab(*group, id, view, layout, win, cx)
                        }))
                        .when(count > visible.len(), |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(cx.theme().popover)
                                    .child(format!("+{}", count - visible.len())),
                            )
                        })
                });
                (position, preview.into_any_element())
            }
        };
        Some(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(5.))
                .child(
                    div()
                        .id("tab-drag-title")
                        .test_support()
                        .text_color(cx.theme().foreground)
                        .child(preview),
                )
                .into_any_element(),
        )
    }
}
