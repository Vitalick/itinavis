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

    pub(crate) fn center(&self, group: PaneId) -> Option<(f32, f32)> {
        let bounds = self.0.borrow().get(&group)?.bounds;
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
        #[cfg(windows)]
        if let Some(result) = native::resolve(win, p, moving_window, preview, cx) {
            return result;
        }
        // Some platforms deliver the release directly to the destination.
        // On those that report a window stack we can also resolve captured input.
        let mut cursor = win.bounds().origin + p;
        if cfg!(target_os = "macos") {
            cursor.y += win.bounds().size.height - win.viewport_size().height;
        }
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
                let mut local = cursor - other.bounds().origin;
                if cfg!(target_os = "macos") {
                    local.y -= other.bounds().size.height - other.viewport_size().height;
                }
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

#[cfg(windows)]
mod native {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromPoint, ScreenToClient,
        },
        UI::WindowsAndMessaging::{
            GA_ROOT, GW_HWNDNEXT, GetAncestor, GetWindow, GetWindowRect, IsIconic, IsWindowVisible,
            WindowFromPoint,
        },
    };

    fn hwnd(win: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(win).ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        }
    }

    // The following frame may cover the receiver. Look behind just that frame,
    // respecting unrelated desktop windows and the actual stacking order.
    fn behind(frame: HWND, p: POINT) -> HWND {
        let mut current = frame;
        let mut rect = RECT::default();
        // SAFETY: user32 validates each borrowed handle, rect is stack-owned.
        // Bound the walk even if the desktop is restacked during hit testing.
        unsafe {
            for _ in 0..512 {
                current = GetWindow(current, GW_HWNDNEXT);
                if current.is_null()
                    || (IsWindowVisible(current) != 0
                        && IsIconic(current) == 0
                        && GetWindowRect(current, &mut rect) != 0
                        && (rect.left..rect.right).contains(&p.x)
                        && (rect.top..rect.bottom).contains(&p.y))
                {
                    return current;
                }
            }
        }
        std::ptr::null_mut()
    }

    pub(super) fn resolve(
        win: &Window,
        pt: Point<Pixels>,
        moving_window: bool,
        preview: Option<AnyWindowHandle>,
        cx: &mut App,
    ) -> Option<Release> {
        let source = hwnd(win)?;
        let mut point_px = POINT {
            x: (f32::from(pt.x) * win.scale_factor()).round() as i32,
            y: (f32::from(pt.y) * win.scale_factor()).round() as i32,
        };
        // SAFETY: the source is borrowed from a live GPUI window. The point
        // is stack-owned and all coordinates below use physical pixels.
        if unsafe { ClientToScreen(source, &mut point_px) } == 0 {
            return Some(Release::Here);
        }
        let mut top = unsafe { GetAncestor(WindowFromPoint(point_px), GA_ROOT) };
        let covered = preview.is_some_and(|handle| {
            handle
                .update(cx, |_, other, _| hwnd(other) == Some(top))
                .unwrap_or(false)
        });
        if covered || (moving_window && top == source) {
            top = behind(top, point_px);
        }
        if source == top {
            return Some(Release::Here);
        }
        let windows = cx.try_global::<Windows>()?.0.clone();
        for target in windows {
            if target.handle == win.window_handle() || target.owner.upgrade().is_none() {
                continue;
            }
            let hit = target.handle.update(cx, |_, other, cx| {
                if hwnd(other) != Some(top) {
                    return None;
                }
                let mut local = point_px;
                // SAFETY: top matches the live target window, local is writable.
                if unsafe { ScreenToClient(top, &mut local) } == 0 {
                    return Some(Release::Here);
                }
                let p = point(
                    px(local.x as f32 / other.scale_factor()),
                    px(local.y as f32 / other.scale_factor()),
                );
                Some(target.at(p, other, cx))
            });
            if let Ok(Some(hit)) = hit {
                return Some(hit);
            }
        }
        Some(Release::Outside(monitor_placement(point_px, cx)))
    }

    fn monitor_placement(p: POINT, cx: &App) -> Option<DesktopDrop> {
        // GPUI Windows uses the HMONITOR value as its display id.
        let monitor = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) };
        let display = cx.find_display(DisplayId::new(monitor as u64))?;
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: cbSize matches the initialized MONITORINFO buffer.
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return None;
        }
        let bounds = display.bounds();
        let scale =
            (info.rcMonitor.right - info.rcMonitor.left) as f32 / f32::from(bounds.size.width);
        let cursor = bounds.origin
            + point(
                px((p.x - info.rcMonitor.left) as f32 / scale),
                px((p.y - info.rcMonitor.top) as f32 / scale),
            );
        Some(DesktopDrop::new(display.as_ref(), cursor))
    }
}
