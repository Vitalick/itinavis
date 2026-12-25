//! The floating preview is purely visual. Keep real tabs and sessions in place until drop.
use super::*;

pub(super) enum DragPreview {
    Pane {
        title: String,
        icons: Vec<assets::IconName>,
    },
    Tabs {
        owner: WeakEntity<Workspace>,
        group: PaneId,
        grabbed: TabId,
        offset: Point<Pixels>,
        bounds: Bounds<Pixels>,
        compact: bool,
    },
}

impl DragPreview {
    pub(super) fn pane(w: &Workspace, group: PaneId, number: usize, cx: &App) -> Self {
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
            title: format!("{} {number}", label("command.dispatch.pane")),
            icons,
        }
    }

    pub(super) fn render(&self, win: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let pointer = win.mouse_position();
        let drag = cx.global::<DockDrag>();
        let (position, preview) = match self {
            Self::Pane { title, icons } => {
                let miniature = div()
                    .id("pane-drag-preview")
                    .test_support()
                    .aria_label(title.clone())
                    .flex()
                    .flex_col()
                    .rounded_md()
                    .shadow_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().tab_bar)
                    .overflow_hidden()
                    .child(div().flex().gap_1().px_1().pt_1().children(
                        icons.iter().enumerate().map(|(i, icon)| {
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
                                .child(Icon::new(icon.clone()).xsmall())
                        }),
                    ))
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(cx.theme().background)
                            .child(title.clone()),
                    );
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
                compact,
            } => {
                // A different strip already renders a full preview at its insertion slot.
                if drag.over.get().is_some_and(|(other, _)| other != *group) {
                    return None;
                }
                let count = drag.moving.len();
                let first = drag
                    .moving
                    .iter()
                    .position(|id| id == grabbed)?
                    .saturating_sub(2);
                let visible = &drag.moving[first..(first + 3).min(count)];
                let index = visible.iter().position(|id| id == grabbed)?;
                let room = (win.viewport_size().width
                    - px(16.)
                    - win.rem_size() * if count > 3 { 3. } else { 0. })
                    / visible.len() as f32;
                let width = bounds.size.width.min(room.max(px(1.)));
                let x = if offset.x >= px(0.) && offset.x < width {
                    offset.x
                } else {
                    width * 0.5
                };
                let y = offset.y.clamp(px(0.), win.rem_size() * 2.25);
                let mut position = pointer - point(x + (width + TAB_GAP) * index as f32, y);
                let in_strip =
                    pointer.y >= bounds.top() - px(6.) && pointer.y <= bounds.bottom() + px(6.);
                let visible = visible.to_vec();
                let preview = owner
                    .update(cx, |w, cx| {
                        if !w.groups.contains_key(group)
                            || !visible.iter().all(|id| w.files.contains_key(id))
                        {
                            return None;
                        }
                        let layout = if in_strip {
                            position.y = if w.settings.tab_bar.bottom {
                                bounds.top()
                            } else {
                                bounds.bottom() - win.rem_size() * 2.25
                            };
                            TabLayout::Floating
                        } else {
                            TabLayout::Detached
                        };
                        Some(
                            div()
                                .flex()
                                .items_center()
                                .gap(TAB_GAP)
                                .children(visible.iter().map(|&id| {
                                    let face = TabFace {
                                        width,
                                        slot_width: Some(width),
                                        compact: *compact || width < win.rem_size() * 7.,
                                        dx: px(0.),
                                        preview: true,
                                        vacated: false,
                                        marked: count > 1,
                                        selected: true,
                                        focused: id == *grabbed,
                                        lift: 1.,
                                    };
                                    w.tab_button(*group, id, face, layout, win, cx)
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
                                }),
                        )
                    })
                    .ok()??;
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
