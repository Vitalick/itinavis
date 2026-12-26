use super::*;
use std::cell::Cell;
use std::rc::Rc;
use vt100::{MouseProtocolEncoding as Encoding, MouseProtocolMode as Mode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScrollSpeed {
    #[default]
    System,
    Percent(u16),
}

impl ScrollSpeed {
    pub(crate) const MIN: u16 = 10;
    pub(crate) const MAX: u16 = 300;

    pub(crate) fn percent(self) -> u16 {
        match self {
            Self::System => 100,
            Self::Percent(value) => value.clamp(Self::MIN, Self::MAX),
        }
    }
}

#[derive(Default)]
pub(super) struct Pointer {
    pub grid: Rc<Cell<Grid>>,
    pub selected: Option<Selection>,
    pub(super) anchor: Option<((u16, u16), bool)>,
    previous: Option<(u16, u16)>,
    speed: ScrollSpeed,
    remainder: f64,
    zoom_remainder: f32,
    pinch: Option<Pinch>,
    alternate: bool,
}

struct Pinch {
    initial: u16,
    // Keep fractional pixels across events. Rounding each small delta
    // separately makes a slow pinch appear to do nothing.
    pixels: f32,
}

impl Pointer {
    fn zoom_steps(&mut self, delta: ScrollDelta) -> i16 {
        match delta {
            // A wheel notch can be configured to scroll several lines.
            ScrollDelta::Lines(p) | ScrollDelta::Pages(p) => {
                self.zoom_remainder = 0.;
                if p.y == 0. { 0 } else { p.y.signum() as i16 }
            }
            ScrollDelta::Pixels(p) => {
                // Accumulate small trackpad events independently of scrollback
                // speed and of the changing terminal cell height.
                let delta = f32::from(p.y) / 40.;
                if self.zoom_remainder * delta < 0. {
                    self.zoom_remainder = 0.;
                }
                let total = self.zoom_remainder + delta;
                self.zoom_remainder = total.fract();
                total as i16
            }
        }
    }

    pub(super) fn set_speed(&mut self, speed: ScrollSpeed) {
        if self.speed != speed {
            self.speed = speed;
            self.remainder = 0.;
        }
    }

    fn steps(&mut self, lines: f32, alternate: bool) -> isize {
        let percent = if alternate { 100 } else { self.speed.percent() };
        let lines = f64::from(lines) * f64::from(percent) / 100.;
        if self.alternate != alternate || self.remainder * lines < 0. {
            self.remainder = 0.;
        }
        self.alternate = alternate;
        let total = self.remainder + lines;
        // GPUI deltas are f32. Keep sub-line motion in higher precision and
        // snap a nearly complete line within the input's rounding error.
        let nearest = total.round();
        if (total - nearest).abs() <= f64::from(f32::EPSILON) {
            self.remainder = 0.;
            nearest as isize
        } else {
            self.remainder = total.fract();
            total as isize
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Grid {
    pub origin: Point<Pixels>,
    pub width: f32,
    pub height: f32,
}

impl Grid {
    fn scroll_lines(self, delta: ScrollDelta, rows: u16) -> f32 {
        // GPUI supplies accelerated distances and momentum as successive deltas.
        match delta {
            ScrollDelta::Pixels(p) => f32::from(p.y) / self.height.max(1.),
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pages(p) => p.y * f32::from(rows),
        }
    }

    fn locate(self, point: Point<Pixels>, (rows, cols): (u16, u16)) -> (u16, u16) {
        let local = point - self.origin;
        let y = f32::from(local.y) / self.height.max(1.);
        let x = f32::from(local.x) / self.width.max(1.);
        ((y as u16).min(rows - 1), (x as u16).min(cols - 1))
    }
}

fn button(button: Option<MouseButton>) -> u8 {
    match button {
        Some(MouseButton::Left) => 0,
        Some(MouseButton::Middle) => 1,
        Some(MouseButton::Right) => 2,
        _ => 3,
    }
}

fn encode(encoding: Encoding, code: u8, up: bool, (row, col): (u16, u16)) -> Option<Vec<u8>> {
    if encoding == Encoding::Sgr {
        let last = if up { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{};{}{last}", col + 1, row + 1).into_bytes());
    }
    let code = if up { code | 3 } else { code };
    let mut bytes = vec![27, b'[', b'M', 32 + code];
    for index in [col, row] {
        let coord = index.checked_add(33)?;
        if encoding == Encoding::Utf8 {
            let c = char::from_u32(u32::from(coord))?;
            bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            bytes.push(u8::try_from(coord).ok()?);
        }
    }
    Some(bytes)
}

impl Shell {
    pub(super) fn report(&mut self, data: Vec<u8>, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if !self.closed
            && let Err(error) = self.terminal.send(data)
        {
            self.error = Some(error.to_string());
            cx.notify();
        }
    }

    fn captures(&self, modifiers: Modifiers) -> bool {
        !self.closed && !modifiers.shift && self.parser.screen().mouse_protocol_mode() != Mode::None
    }

    fn track(
        &mut self,
        code: u8,
        up: bool,
        at: (u16, u16),
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        let code = code | (8 * u8::from(modifiers.alt)) | (16 * u8::from(modifiers.control));
        let screen = self.parser.screen();
        if let Some(row) = screen.host_row(at.0)
            && let Some(data) = encode(screen.mouse_protocol_encoding(), code, up, (row, at.1))
        {
            self.report(data, cx);
        }
        cx.stop_propagation();
    }

    pub(super) fn press(
        &mut self,
        event: &MouseDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A terminal can consume mouse events before the outer pane sees them.
        // Align the workspace target with the PTY that will handle Paste.
        if !self.focus.is_focused(win) {
            let shell = cx.entity_id();
            let _ =
                self.owner.update(cx, |w, cx| {
                    if let Some((&id, _)) = w.files.iter().find(|(_, slot)| {
                        slot.shell.as_ref().is_some_and(|s| s.entity_id() == shell)
                    }) {
                        w.activate(id, cx);
                    }
                });
        }
        win.focus(&self.focus, cx);
        let screen = self.parser.screen();
        let at = self
            .pointer
            .grid
            .get()
            .locate(event.position, screen.size());
        self.pointer.anchor = None;
        self.pointer.previous = Some(at);
        if self.captures(event.modifiers) {
            self.track(button(Some(event.button)), false, at, event.modifiers, cx);
        } else if event.button == MouseButton::Left {
            self.pointer.anchor = Some((at, event.modifiers.alt));
            self.pointer.selected = match event.click_count {
                1 => None,
                2 => Some(Selection::word(screen, at)),
                _ => Some(Selection::new(
                    (at.0, 0),
                    (at.0, screen.size().1 - 1),
                    false,
                )),
            };
        }
        cx.notify();
    }

    pub(super) fn release(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.pointer.anchor.take().is_some() {
            self.search_selection_changed(cx);
        } else if self.captures(event.modifiers) {
            if self.parser.screen().mouse_protocol_mode() != Mode::Press {
                let at = self
                    .pointer
                    .grid
                    .get()
                    .locate(event.position, self.parser.screen().size());
                self.track(button(Some(event.button)), true, at, event.modifiers, cx);
            }
            cx.stop_propagation();
        }
    }

    pub(super) fn motion(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let screen = self.parser.screen();
        let at = self
            .pointer
            .grid
            .get()
            .locate(event.position, screen.size());
        if self.pointer.previous.replace(at) == Some(at) {
            return;
        }
        if event.pressed_button == Some(MouseButton::Left)
            && let Some((anchor, block)) = self.pointer.anchor
        {
            self.pointer.selected = Some(Selection::new(anchor, at, block));
            cx.notify();
            return;
        }
        let mode = screen.mouse_protocol_mode();
        if self.captures(event.modifiers)
            && (mode == Mode::AnyMotion
                || mode == Mode::ButtonMotion && event.pressed_button.is_some())
        {
            self.track(
                32 | button(event.pressed_button),
                false,
                at,
                event.modifiers,
                cx,
            );
        }
    }

    pub(super) fn pinch(&mut self, event: &PinchEvent, win: &mut Window, cx: &mut Context<Self>) {
        win.prevent_default();
        cx.stop_propagation();
        self.pointer.remainder = 0.;
        self.pointer.zoom_remainder = 0.;
        if self.locked() {
            self.pointer.pinch = None;
            return;
        }
        let current = self.appearance.size.pixels();
        let mut pinch = self
            .pointer
            .pinch
            .take()
            .filter(|_| event.phase != TouchPhase::Started)
            .unwrap_or(Pinch {
                initial: current,
                pixels: f32::from(current),
            });
        let target = if event.phase == TouchPhase::Cancelled {
            pinch.initial
        } else {
            if event.delta.is_finite() {
                pinch.pixels = (pinch.pixels * (1. + event.delta)).clamp(
                    f32::from(*FontSize::RANGE.start()),
                    f32::from(*FontSize::RANGE.end()),
                );
            }
            let target = pinch.pixels.round() as u16;
            if event.phase != TouchPhase::Ended {
                self.pointer.pinch = Some(pinch);
            }
            target
        };
        if target != current {
            self.zoom(Zoom::Step(target as i16 - current as i16), cx);
        }
    }

    pub(super) fn scroll(&mut self, event: &ScrollEvent, win: &mut Window, cx: &mut Context<Self>) {
        if event.touch_phase == TouchPhase::Started {
            self.pointer.remainder = 0.;
            self.pointer.zoom_remainder = 0.;
        }
        if self.locked() || event.touch_phase == TouchPhase::Cancelled {
            self.pointer.remainder = 0.;
            self.pointer.zoom_remainder = 0.;
            return;
        }
        if Zoom::modifier(event.modifiers, cx.platform_info().is_mac()) && !event.modifiers.shift {
            win.prevent_default();
            cx.stop_propagation();
            self.pointer.remainder = 0.;
            let delta = self.pointer.zoom_steps(event.delta);
            if delta != 0 {
                self.zoom(Zoom::Step(delta), cx);
            }
            return;
        }
        self.pointer.zoom_remainder = 0.;
        let screen = self.parser.screen();
        let rows = screen.size().0;
        let grid = self.pointer.grid.get();
        let delta = grid.scroll_lines(event.delta, rows);
        if delta == 0. || !delta.is_finite() {
            return;
        }
        if self.captures(event.modifiers) {
            // Mouse protocols report wheel buttons. Let the program choose the distance.
            self.pointer.remainder = 0.;
            let at = grid.locate(event.position, screen.size());
            let code = if delta > 0. { 64 } else { 65 };
            self.track(code, false, at, event.modifiers, cx);
            return;
        }
        cx.stop_propagation();
        let alternate = screen.alternate_screen();
        let lines = self.pointer.steps(delta, alternate);
        if lines == 0 {
            return;
        }
        if alternate {
            if !self.closed && !event.modifiers.shift {
                let arrow = cursor_key(
                    screen.application_cursor(),
                    if lines > 0 { b'A' } else { b'B' },
                );
                // Bound input from a single event and enqueue it as one write.
                self.report(
                    arrow.repeat(lines.unsigned_abs().min(usize::from(rows))),
                    cx,
                );
            }
            return;
        }
        let screen = self.parser.screen_mut();
        let offset = screen.scrollback();
        screen.set_scrollback(offset.saturating_add_signed(lines));
        if screen.scrollback() != offset {
            self.pointer.selected = None;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Encoding, Grid, Pointer, ScrollSpeed, encode};
    use gpui_kit::{ScrollDelta, point};

    #[test]
    fn scrollback_speed_scales_distance_and_resets_fractional_motion() {
        let mut pointer = Pointer::default();
        pointer.set_speed(ScrollSpeed::Percent(75));
        assert_eq!(pointer.steps(4., false), 3);
        assert_eq!(pointer.steps(1., false), 0);
        pointer.set_speed(ScrollSpeed::Percent(175));
        assert_eq!(pointer.steps(4., false), 7);
        assert_eq!(pointer.steps(0.25, false), 0);
        assert_eq!(pointer.steps(0.75, true), 0);
        assert_eq!(pointer.steps(0.25, true), 1);
        assert_eq!(pointer.steps(-4., true), -4);
        pointer.set_speed(ScrollSpeed::System);
        assert_eq!(pointer.steps(4., false), 4);
        assert_eq!(pointer.steps(0.5, false), 0);
        assert_eq!(pointer.steps(-1., false), -1);
    }

    #[test]
    fn precision_wheel_matches_a_full_notch_in_both_directions() {
        let mut pointer = Pointer::default();
        // Windows delivers 120 units per notch, here at three lines per notch.
        for direction in [1., -1.] {
            let unit = direction / 120. * 3.;
            for _ in 0..3 {
                let moved: isize = (0..40).map(|_| pointer.steps(unit, false)).sum();
                assert_eq!(moved, direction as isize);
            }
        }
        pointer.set_speed(ScrollSpeed::Percent(10));
        for _ in 0..9 {
            assert_eq!(pointer.steps(1., false), 0);
        }
        assert_eq!(pointer.steps(1., false), 1);
    }

    #[test]
    fn page_wheel_setting_uses_viewport_height() {
        let grid = Grid::default();
        let pages = |count| ScrollDelta::Pages(point(0., count));
        assert_eq!(grid.scroll_lines(pages(1.), 24), 24.);
        assert_eq!(grid.scroll_lines(pages(-0.5), 40), -20.);
        assert_eq!(grid.scroll_lines(pages(0.25), 25), 6.25);
    }

    #[test]
    fn encodes_release_large_coordinates_and_motion() {
        assert_eq!(
            encode(Encoding::Sgr, 2, true, (6, 40)).unwrap(),
            b"\x1b[<2;41;7m"
        );
        assert_eq!(
            encode(Encoding::Default, 0, true, (0, 1)).unwrap(),
            b"\x1b[M#\"!"
        );
        assert_eq!(
            encode(Encoding::Utf8, 32, false, (0, 222)).unwrap(),
            b"\x1b[M@\xc3\xbf!"
        );
        assert!(encode(Encoding::Default, 1, false, (0, 223)).is_none());
    }
}
