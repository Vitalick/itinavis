//! Resolve captured pointer events in the receiving window's client coordinates.
use super::*;
use std::{cell::RefCell, rc::Rc};

pub(in crate::tabs) const INSERTION_WIDTH: Pixels = px(4.);

#[derive(Clone, Copy)]
pub(in crate::tabs) struct Landing {
    pub(in crate::tabs) group: PaneId,
    pub(in crate::tabs) before: Option<TabId>,
    pub(in crate::tabs) placement: Placement,
}

impl Landing {
    pub(super) fn append(group: PaneId) -> Self {
        Self {
            group,
            before: None,
            placement: Placement::Center,
        }
    }
}

pub(in crate::tabs) enum Release {
    Here,
    Outside(Option<DesktopDrop>),
    Window(Target, Option<Landing>, Bounds<Pixels>, Point<Pixels>),
}

#[derive(Default)]
struct Area {
    bounds: Bounds<Pixels>,
    tabs: Vec<(TabId, Bounds<Pixels>)>,
}

// Keep client-local geometry for the last painted layout. During Win32 mouse
// capture the receiving window never sees a move, so its mouse_position is stale.
#[derive(Clone, Default)]
pub(crate) struct WindowAreas(Rc<RefCell<BTreeMap<PaneId, Area>>>);

impl WindowAreas {
    pub(in crate::tabs) fn tab_bounds(&self, group: PaneId, tab: TabId) -> Option<Bounds<Pixels>> {
        self.0
            .borrow()
            .get(&group)?
            .tabs
            .iter()
            .find_map(|&(id, bounds)| (id == tab).then_some(bounds))
    }

    pub(in crate::tabs) fn bounds(&self, group: PaneId) -> Option<Bounds<Pixels>> {
        Some(self.0.borrow().get(&group)?.bounds)
    }

    pub(crate) fn center(&self, group: PaneId) -> Option<(f32, f32)> {
        let bounds = self.bounds(group)?;
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return None;
        }
        let center = bounds.center();
        Some((center.x.into(), center.y.into()))
    }

    pub(crate) fn retain_groups(&self, groups: &BTreeMap<PaneId, Group>) {
        self.0.borrow_mut().retain(|id, _| groups.contains_key(id));
    }

    pub(in crate::tabs) fn pane(&self, group: PaneId, bounds: Bounds<Pixels>) {
        self.0.borrow_mut().entry(group).or_default().bounds = bounds;
    }

    pub(in crate::tabs) fn remaining(
        &self,
        group: PaneId,
        removed: &[TabId],
        visible: &[TabId],
    ) -> Option<Vec<Bounds<Pixels>>> {
        let areas = self.0.borrow();
        let tabs = &areas.get(&group)?.tabs;
        // A page switch can replace some or all of the visible tabs.
        let peers = tabs.iter().filter(|(id, _)| !removed.contains(id));
        peers
            .clone()
            .map(|(id, _)| id)
            .eq(visible)
            .then(|| peers.map(|(_, bounds)| *bounds).collect())
    }

    pub(in crate::tabs) fn strip(
        &self,
        group: PaneId,
        ids: &[TabId],
        rects: &[Bounds<Pixels>],
        clip: Option<Bounds<Pixels>>,
    ) {
        let mut areas = self.0.borrow_mut();
        let area = areas.entry(group).or_default();
        area.tabs.clear();
        area.tabs.extend(
            ids.iter()
                .copied()
                .zip(rects.iter().map(|r| clip.map_or(*r, |v| r.intersect(&v)))),
        );
    }
}

impl Workspace {
    pub(in crate::tabs) fn landing(
        &self,
        p: Point<Pixels>,
        viewport: Size<Pixels>,
    ) -> (Option<Landing>, Bounds<Pixels>) {
        let full = Bounds::new(Point::default(), viewport);
        if self.files.is_empty() || self.expanded {
            return (None, full);
        }
        let areas = self.window_areas.0.borrow();
        for (&group, area) in areas.iter() {
            if !self.groups.contains_key(&group)
                || self
                    .preview
                    .as_ref()
                    .is_some_and(|link| link.target == group)
                || (self.solo && self.group(self.active) != group)
                || !area.bounds.contains(&p)
            {
                continue;
            }
            let mut to = Landing::append(group);
            let strip = area
                .tabs
                .first()
                .filter(|(_, r)| p.y >= r.top() - px(8.) && p.y <= r.bottom() + px(8.));
            if let Some((_, first)) = strip {
                let before = area.tabs.iter().find(|(_, r)| p.x <= r.center().x);
                to.before = before.map(|(id, _)| *id);
                // Cross-window drags use the receiving window's measured slots.
                let x =
                    before.map_or_else(|| area.tabs.last().unwrap().1.right(), |(_, r)| r.left());
                let marker = Bounds::new(
                    point(x - INSERTION_WIDTH * 0.5, first.top()),
                    size(INSERTION_WIDTH, first.size.height),
                );
                return (Some(to), marker);
            }
            let b = area.bounds;
            let x = f32::from(p.x - b.left()) / f32::from(b.size.width);
            let y = f32::from(p.y - b.top()) / f32::from(b.size.height);
            to.placement = if x < 0.24 {
                Placement::Left
            } else if x > 0.76 {
                Placement::Right
            } else if y < 0.24 {
                Placement::Above
            } else if y > 0.76 {
                Placement::Below
            } else {
                Placement::Center
            };
            return (
                Some(to),
                super::super::strip::destination(area.bounds, to.placement),
            );
        }
        (
            None,
            areas
                .get(&self.group(self.active))
                .map_or(full, |a| a.bounds),
        )
    }
}

impl Target {
    pub(in crate::tabs) fn for_handle(handle: AnyWindowHandle, cx: &App) -> Option<Self> {
        cx.try_global::<Windows>()?
            .0
            .iter()
            .find(|t| t.handle == handle)
            .cloned()
    }

    pub(in crate::tabs) fn at(&self, p: Point<Pixels>, win: &mut Window, cx: &mut App) -> Release {
        if win.has_active_dialog(cx) {
            return Release::Here;
        }
        let Some(owner) = self.owner.upgrade() else {
            return Release::Here;
        };
        let (to, area) = owner.read(cx).landing(p, win.viewport_size());
        Release::Window(self.clone(), to, area, p)
    }
}

#[derive(Clone, Copy)]
pub(in crate::tabs) struct DesktopDrop {
    pub(in crate::tabs) pointer: Point<Pixels>,
    size: Size<Pixels>,
    display: DisplayId,
}

impl DesktopDrop {
    fn new(screen: &dyn PlatformDisplay, pointer: Point<Pixels>) -> Self {
        let area = screen.visible_bounds();
        Self {
            pointer,
            size: size(
                px(1060.).min(area.size.width),
                px(700.).min(area.size.height),
            ),
            display: screen.id(),
        }
    }

    // The preview refines this estimate using the actual tab after its first layout.
    pub(in crate::tabs) fn initial_grab(self, rem: Pixels, bottom: bool) -> Point<Pixels> {
        point(
            rem * 10.,
            if bottom {
                self.size.height - rem * 6.
            } else {
                rem * 3.5
            },
        )
    }

    pub(in crate::tabs) fn at(self, grab: Point<Pixels>) -> (WindowBounds, DisplayId) {
        // Clamping the whole frame to the screen pulls the tab away from
        // the pointer near the right and bottom edges.
        let bounds = Bounds::new(self.pointer - grab, self.size);
        (WindowBounds::Windowed(bounds), self.display)
    }
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Native;
#[cfg(not(any(windows, target_os = "macos")))]
mod gpui;
#[cfg(not(any(windows, target_os = "macos")))]
use gpui::Native;

trait WindowHit {
    fn resolve(
        _win: &Window,
        _p: Point<Pixels>,
        _moving_window: bool,
        _preview: Option<AnyWindowHandle>,
        _cx: &mut App,
    ) -> Option<Release> {
        None
    }

    fn client_origin(win: &Window) -> Point<Pixels> {
        win.bounds().origin
    }
}

impl Release {
    pub(in crate::tabs) fn resolve(
        win: &Window,
        p: Point<Pixels>,
        moving_window: bool,
        preview: Option<AnyWindowHandle>,
        cx: &mut App,
    ) -> Self {
        if !moving_window && Bounds::new(Point::default(), win.viewport_size()).contains(&p) {
            return Self::Here;
        }
        if let Some(result) = Native::resolve(win, p, moving_window, preview, cx) {
            return result;
        }
        // Some platforms deliver the release directly to the destination.
        // On those that report a window stack we can also resolve captured input.
        let cursor = Native::client_origin(win) + p;
        for handle in super::super::strip::motion::window_stack(win, cx) {
            if handle == win.window_handle() || Some(handle) == preview {
                continue;
            }
            let hit = handle.update(cx, |_, other, cx| {
                if !other.bounds().contains(&cursor)
                    || !super::super::strip::motion::accepts_drop(other)
                {
                    return None;
                }
                let local = cursor - Native::client_origin(other);
                Target::for_handle(handle, cx).map(|t| t.at(local, other, cx))
            });
            if let Ok(Some(hit)) = hit {
                return hit;
            }
        }
        Self::Outside(
            cx.displays()
                .into_iter()
                .find(|d| d.bounds().contains(&cursor))
                .or_else(|| win.display(cx))
                .map(|d| DesktopDrop::new(d.as_ref(), cursor)),
        )
    }
}
