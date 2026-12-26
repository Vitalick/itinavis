//! Animate both strips using their own flex layouts. A tab can be much
//! wider here than in the source pane, and inserting it can resize all peers.
use super::*;

type Slots = Rc<RefCell<Vec<Bounds<Pixels>>>>;

#[derive(Clone)]
pub(super) struct Strip {
    gap: Option<usize>,
    from: Rc<Vec<Bounds<Pixels>>>,
    live: Slots,
    progress: TransitionState<f32>,
}

pub(super) struct Frame {
    from: Rc<Vec<Bounds<Pixels>>>,
    live: Slots,
    pub progress: f32,
}

// Reserve just enough space for the raised preview and its focus indicator.
// Each edge then interpolates on the same timeline, so neighbouring faces
// cannot overlap, even when the pointer reverses during the transition.
fn open_gap(
    slots: &mut Vec<Bounds<Pixels>>,
    index: usize,
    original: &[Bounds<Pixels>],
    rem: Pixels,
) {
    // When the pointer zigzags, reuse any room left by the previous gap.
    // Repeatedly taking the full width from the same tab would collapse it.
    let reserve = rem * 2. + TAB_GAP;
    let mut gap = original[0];
    gap.size.width = reserve - TAB_GAP;
    if index == slots.len() {
        let last = &mut slots[index - 1];
        gap.origin.x = last.right().max(original[index - 1].right()) - gap.size.width;
        last.size.width = last.size.width.min(gap.left() - TAB_GAP - last.left());
    } else {
        gap.origin.x = if index == 0 {
            original[0].left()
        } else {
            slots[index - 1].right() + TAB_GAP
        };
        let next = &mut slots[index];
        let shift = (gap.right() + TAB_GAP - next.left()).max(px(0.));
        next.origin.x += shift;
        next.size.width -= shift;
    }
    slots.insert(index, gap);
}

impl Strip {
    fn sample(self, changed: bool, win: &mut Window, cx: &mut App) -> Frame {
        let policy = Transition::new(SLIDE_DURATION);
        if changed {
            self.progress.sample(0., policy.clone(), win, cx);
        }
        Frame {
            from: self.from,
            live: self.live,
            progress: self.progress.sample(1., policy, win, cx).value,
        }
    }
}

/// Interpolate the surviving faces from the last paint, including any
/// in-progress reorder. A fast drag can cross panes on its first move.
pub(super) fn departure(
    group: PaneId,
    visible: &[TabId],
    areas: &WindowAreas,
    win: &mut Window,
    cx: &mut App,
) -> Option<Frame> {
    if cx.reduce_motion() || visible.is_empty() {
        return None;
    }
    let drag = cx.global::<DockDrag>();
    let Drag::Tab(_) = drag.source else {
        return None;
    };
    let (strip, fresh) = {
        let mut strips = drag.receivers.borrow_mut();
        if let Some(strip) = strips.get(&group) {
            if strip.from.len() != visible.len() {
                strips.remove(&group);
                return None;
            }
            (strip.clone(), false)
        } else {
            let from = areas.remaining(group, &drag.moving, visible)?;
            let strip = Strip {
                gap: None,
                live: Rc::new(RefCell::new(from.clone())),
                from: Rc::new(from),
                progress: TransitionState::default(),
            };
            strips.insert(group, strip.clone());
            (strip, true)
        }
    };
    Some(strip.sample(fresh, win, cx))
}

// Tab ids belong to a single workspace. Render the incoming face with its
// owner while the receiver reserves space without changing its tab order.
pub(super) struct IncomingTab {
    pub index: usize,
    owner: Entity<Workspace>,
    group: PaneId,
    id: TabId,
}

impl IncomingTab {
    pub(super) fn at(group: PaneId, visible: &[TabId], win: &Window, cx: &App) -> Option<Self> {
        let drag = cx.try_global::<DockDrag>()?;
        let target = drag.foreign.get()?;
        let (pane, before) = target.insertion?;
        if !cx.has_active_drag() || target.handle != win.window_handle() || group != pane {
            return None;
        }
        let badge = drag.badge.upgrade()?;
        let DragPreview::Tabs {
            owner,
            group,
            grabbed,
            ..
        } = &badge.read(cx).preview
        else {
            return None;
        };
        let owner = owner.upgrade()?;
        if !owner.read(cx).groups.get(group)?.tabs.contains(grabbed) {
            return None;
        }
        let index = before
            .and_then(|id| visible.iter().position(|&t| t == id))
            .unwrap_or(visible.len());
        Some(Self {
            index,
            owner,
            group: *group,
            id: *grabbed,
        })
    }

    pub(super) fn render(
        &self,
        width: Pixels,
        slot_width: Option<Pixels>,
        available_width: Pixels,
        frame: Option<&Frame>,
        win: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.owner.update(cx, |w, cx| {
            let view = TabView {
                width,
                slot_width,
                available_width,
                dx: px(0.),
                preview: true,
                vacated: false,
                marked: false,
                selected: true,
                focused: true,
                lift: 1.,
            };
            let tab = w.render_tab(self.group, self.id, view, TabLayout::Floating, win, cx);
            if let Some(frame) = frame.filter(|f| f.progress < 1.) {
                frame.render_animated_tab(
                    self.index,
                    tab,
                    w.render_tab(self.group, self.id, view, TabLayout::Fitted, win, cx),
                )
            } else {
                tab
            }
        })
    }
}

pub(super) fn foreign_frame(
    group: PaneId,
    visible: &[TabId],
    index: usize,
    areas: &WindowAreas,
    win: &mut Window,
    cx: &mut App,
) -> Option<Frame> {
    let original = areas.remaining(group, &[], visible)?;
    interpolate(group, visible.len(), Some(index), &original, true, win, cx)
}

pub(super) fn frame(
    group: PaneId,
    count: usize,
    gap: Option<usize>,
    win: &mut Window,
    cx: &mut App,
) -> Option<Frame> {
    let original = cx.global::<DockDrag>().slots.borrow().get(&group)?.clone();
    interpolate(group, count, gap, &original, false, win, cx)
}

fn interpolate(
    group: PaneId,
    count: usize,
    gap: Option<usize>,
    original: &[Bounds<Pixels>],
    foreign: bool,
    win: &mut Window,
    cx: &mut App,
) -> Option<Frame> {
    if cx.reduce_motion() {
        return None;
    }
    let (strip, changed) = {
        let drag = cx.global::<DockDrag>();
        let mut receivers = if foreign {
            drag.foreign_receivers.borrow_mut()
        } else {
            drag.receivers.borrow_mut()
        };
        // A resize can change the visible page while a drag is active.
        if original.len() != count || count == 0 {
            receivers.remove(&group);
            return None;
        }
        let strip = match receivers.entry(group) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                gap?;
                let slots = original.to_vec();
                entry.insert(Strip {
                    gap: None,
                    from: Rc::default(),
                    live: Rc::new(RefCell::new(slots)),
                    progress: TransitionState::default(),
                })
            }
        };
        let changed = strip.gap != gap;
        if changed {
            // Retarget from the last painted frame, even when the previous
            // gap hasn't finished opening or closing.
            let mut from = strip.live.borrow().clone();
            if let Some(old) = strip.gap {
                from.remove(old);
            }
            if let Some(index) = gap {
                open_gap(&mut from, index, original, win.rem_size());
                if from.iter().any(|b| b.size.width < win.rem_size() * 2.) {
                    receivers.remove(&group);
                    return None;
                }
            }
            strip.live.borrow_mut().clone_from(&from);
            strip.from = Rc::new(from);
            strip.gap = gap;
            strip.progress = TransitionState::default();
        }
        (strip.clone(), changed)
    };
    let frame = strip.sample(changed, win, cx);
    if frame.progress == 1. && gap.is_none() {
        cx.global::<DockDrag>()
            .receivers
            .borrow_mut()
            .remove(&group);
        return None;
    }
    Some(frame)
}

impl Frame {
    pub(super) fn render_animated_tab(
        &self,
        index: usize,
        natural: AnyElement,
        button: AnyElement,
    ) -> AnyElement {
        AnimatedTab {
            index,
            natural,
            button,
            progress: self.progress,
            start: self.from[index],
            live: self.live.clone(),
        }
        .into_any()
    }

    pub(super) fn apply(&self, faces: &mut [Bounds<Pixels>]) {
        let mut live = self.live.borrow_mut();
        if self.progress == 1. {
            live.copy_from_slice(faces);
        } else {
            faces.copy_from_slice(&live);
        }
    }
}

struct AnimatedTab {
    index: usize,
    natural: AnyElement,
    button: AnyElement,
    progress: f32,
    start: Bounds<Pixels>,
    live: Slots,
}

impl Element for AnimatedTab {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        win: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // Only the natural face participates in flex sizing, including the
        // close button, protocol badge and intrinsic title width.
        (
            win.with_id("tab-measure", |win| self.natural.request_layout(win, cx)),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        mut bounds: Bounds<Pixels>,
        _: &mut (),
        win: &mut Window,
        cx: &mut App,
    ) {
        // The strip already animates the vertical lift independently.
        bounds.origin.x = self.start.left() + (bounds.left() - self.start.left()) * self.progress;
        bounds.size.width =
            self.start.size.width + (bounds.size.width - self.start.size.width) * self.progress;
        bounds = win.pixel_snap_bounds(bounds);
        bounds.size =
            self.button
                .layout_as_root(bounds.size.map(AvailableSpace::Definite), win, cx);
        self.live.borrow_mut()[self.index] = bounds;
        self.button.prepaint_at(bounds.origin, win, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        win: &mut Window,
        cx: &mut App,
    ) {
        let bounds = self.live.borrow()[self.index];
        win.with_content_mask(Some(ContentMask { bounds }), |win| {
            self.button.paint(win, cx)
        });
    }
}
