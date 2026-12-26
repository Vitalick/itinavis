use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
        ScreenToClient,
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

pub(super) struct Native;

impl WindowHit for Native {
    fn resolve(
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
    let scale = (info.rcMonitor.right - info.rcMonitor.left) as f32 / f32::from(bounds.size.width);
    let cursor = bounds.origin
        + point(
            px((p.x - info.rcMonitor.left) as f32 / scale),
            px((p.y - info.rcMonitor.top) as f32 / scale),
        );
    Some(DesktopDrop::new(display.as_ref(), cursor))
}
