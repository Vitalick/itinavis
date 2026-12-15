//! Animate the receiving strip using its own flex layout. A tab can be much
//! wider here than in the source pane, and inserting it can resize all peers.
use super::*;

type Slots = Rc<RefCell<Vec<Bounds<Pixels>>>>;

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

pub(super) fn frame(
    group: PaneId,
    count: usize,
    gap: Option<usize>,
    win: &mut Window,
    cx: &mut App,
) -> Option<Frame> {
    if cx.reduce_motion() {
        return None;
    }
    let (mut frame, progress, changed) = {
        let drag = cx.global::<DockDrag>();
        let mut receivers = drag.receivers.borrow_mut();
        let original = drag.slots.borrow();
        let original = original.get(&group)?;
        // A resize can change the visible page while a drag is active.
        if original.len() != count || count == 0 {
            receivers.remove(&group);
            return None;
        }
        let strip = match receivers.entry(group) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                gap?;
                let slots = original.clone();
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
        let frame = Frame {
            from: strip.from.clone(),
            live: strip.live.clone(),
            progress: 0.,
        };
        (frame, strip.progress.clone(), changed)
    };
    let policy = Transition::new(SLIDE_DURATION);
    if changed {
        progress.sample(0., policy.clone(), win, cx);
    }
    frame.progress = progress.sample(1., policy, win, cx).value;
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
    pub(super) fn tab(&self, index: usize, natural: AnyElement, button: AnyElement) -> AnyElement {
        Tab {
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

struct Tab {
    index: usize,
    natural: AnyElement,
    button: AnyElement,
    progress: f32,
    start: Bounds<Pixels>,
    live: Slots,
}

impl Element for Tab {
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
