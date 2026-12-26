//! A terminal is already laid out on a fixed grid. For a compatible face,
//! resolve its printable ASCII glyphs once instead of shaping every changed
//! number, space and coloured meter in a full-screen application.
mod aliased;
mod symbols;
use super::*;
use gpui_kit::{LineLayout, ShapedGlyphs, ShapedLine, ShapedRun, StrikethroughStyle};
use itinavis_terminal::Style as CellStyle;
use std::cell::RefCell;
use std::{ops::Range, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CursorState {
    Hidden,
    Inactive,
    Active,
}

impl CursorState {
    pub(super) fn for_terminal(closed: bool, focused: bool) -> Self {
        if closed {
            Self::Hidden
        } else if focused {
            Self::Active
        } else {
            Self::Inactive
        }
    }
}

#[derive(Default)]
pub(super) struct Display {
    thumbnail_scale: Option<f32>,
    screen: Option<Rc<Frame>>,
    faces: Option<Rc<Faces>>,
    blink: Option<Task<()>>,
    hidden: Rc<std::cell::Cell<bool>>,
}

struct Frame {
    size: (u16, u16),
    offset: usize,
    connected: bool,
    block: bool,
    selected: Option<Selection>,
    palette: Palette,
    cursor: Option<(u16, u16, design::Cursor, u32)>,
    blinking: bool,
    text: SharedString,
    runs: Vec<(Range<usize>, CellStyle)>,
    columns: Vec<Vec<u16>>,
}

impl Display {
    #[cfg(test)]
    pub(super) fn has_grid(&self) -> bool {
        self.faces
            .as_ref()
            .is_some_and(|faces| faces.glyphs[0].is_some() && faces.glyphs[1].is_some())
    }

    pub(super) fn invalidate(&mut self) {
        self.screen = None;
    }

    pub(super) fn animate<T: 'static>(
        &mut self,
        active: bool,
        options: &design::Options,
        cx: &mut Context<T>,
    ) {
        let needed = active
            && self.screen.as_ref().is_some_and(|frame| {
                (frame.connected && options.blink_cursor && frame.offset == 0) || frame.blinking
            });
        if !needed {
            self.hidden.set(false);
            self.blink = None;
        } else if self.blink.as_ref().is_none_or(Task::is_ready) {
            let hidden = self.hidden.clone();
            self.blink = Some(cx.spawn(async move |owner, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(550))
                    .await;
                hidden.set(!hidden.get());
                let _ = owner.update(cx, |_, cx| cx.notify());
            }));
        }
    }

    pub(super) fn fit_thumbnail(&mut self, scale: f32) {
        self.thumbnail_scale = Some(scale);
    }

    pub(super) fn view(
        &mut self,
        screen: &vt100::Screen,
        state: CursorState,
        palette: &Palette,
        selected: Option<Selection>,
        appearance: &Appearance,
        window: &Window,
    ) -> Div {
        let options = &appearance.options;
        let mut palette = palette.clone();
        let hidden = state == CursorState::Active && self.hidden.get();
        palette.set_blink_hidden(hidden);
        let visible =
            state != CursorState::Hidden && !screen.hide_cursor() && screen.scrollback() == 0;
        let show = visible && !(options.blink_cursor && hidden);
        let block = show && state == CursorState::Active && options.cursor == design::Cursor::Block;
        let cursor = (show && !block).then(|| {
            let (y, x) = screen.display_cursor_position();
            (
                y,
                x.min(screen.size().1.saturating_sub(1)),
                options.cursor,
                options.text.cursor.unwrap_or(palette.plain().foreground()),
            )
        });
        if self.screen.as_ref().is_none_or(|old| {
            old.size != screen.size()
                || old.offset != screen.scrollback()
                || old.connected != visible
                || old.cursor != cursor
                || old.block != block
                || old.selected != selected
                || old.palette != palette
        }) {
            let (text, runs) = palette.render_selected(screen, block, selected);
            let (rows, cols) = screen.size();
            let blinking = options.text.blink
                && (0..rows)
                    .any(|r| (0..cols).any(|c| screen.cell(r, c).is_some_and(|cell| cell.blink())));
            let columns = if text.is_ascii() {
                Vec::new()
            } else {
                text.split('\n')
                    .enumerate()
                    .map(|(row, line)| cell_columns(screen, row as u16, line))
                    .collect()
            };
            self.screen = Some(Rc::new(Frame {
                size: screen.size(),
                offset: screen.scrollback(),
                connected: visible,
                cursor,
                blinking,
                block,
                selected,
                palette,
                text: text.into(),
                runs,
                columns,
            }));
        }
        let frame = self.screen.as_ref().unwrap();
        let face = appearance.face;
        let (size, height) = appearance.metrics();
        let scale = self.thumbnail_scale.unwrap_or(1.);
        let size = size.to_pixels(window.rem_size()) * scale;
        let height = height.to_pixels(window.rem_size()) * scale;
        let font = appearance.font();
        if self.faces.as_ref().is_none_or(|f| {
            f.font != font
                || f.size != size
                || f.spacing != options.character_spacing
                || f.scale != window.scale_factor()
                || f.raster.is_none() != options.smooth
        }) {
            let mut faces = Faces::new(font, size, window);
            faces.spacing = options.character_spacing;
            faces.width *= f32::from(faces.spacing) / 100.;
            if !options.smooth {
                faces.raster = Some(RefCell::new(aliased::Raster::new(
                    &faces.font,
                    size,
                    faces.scale,
                )));
            }
            self.faces = Some(Rc::new(faces));
        }
        let faces = self.faces.as_ref().unwrap();
        let frame = frame.clone();
        let faces = faces.clone();
        div().overflow_hidden().children(options.wallpaper()).child(
            canvas(
                |_, _, _| (),
                move |bounds, _, win, cx| frame.paint(bounds, height, &faces, face, win, cx),
            )
            .absolute()
            .size_full(),
        )
    }
}

struct Faces {
    font: Font,
    size: Pixels,
    width: Pixels,
    spacing: u16,
    scale: f32,
    raster: Option<RefCell<aliased::Raster>>,
    glyphs: [Option<Glyphs>; 4],
    symbols: RefCell<symbols::Fallbacks>,
}

struct Glyphs {
    font: FontId,
    ids: Vec<GlyphId>,
    ascent: Pixels,
    descent: Pixels,
}

fn index(style: CellStyle) -> usize {
    usize::from(style.is_bold()) + 2 * usize::from(style.is_italic())
}

impl Faces {
    fn new(font: Font, size: Pixels, win: &Window) -> Self {
        let system = win.text_system();
        let width = system
            .ch_advance(system.resolve_font(&font), size)
            .ok()
            .filter(|width| *width > px(0.))
            .unwrap_or(size * 0.63);
        let sample: SharedString = (b' '..=b'~').map(char::from).collect::<String>().into();
        let glyphs = std::array::from_fn(|i| {
            let mut font = font.clone();
            if i & 1 != 0 {
                font.weight = FontWeight::BOLD;
            }
            if i & 2 != 0 {
                font.style = FontStyle::Italic;
            }
            let runs = [TextRun {
                len: sample.len(),
                font,
                ..Default::default()
            }];
            let line = system.shape_line(sample.clone(), size, &runs, None);
            let [run] = line.runs.as_slice() else {
                return None;
            };
            if run.glyphs.len() != sample.len()
                || run.glyphs.iter().enumerate().any(|(slot, g)| {
                    g.is_emoji
                        || g.index != slot
                        || g.position.y != px(0.)
                        || f32::from(g.position.x - width * slot as f32).abs() > 0.05
                })
            {
                return None;
            }
            Some(Glyphs {
                font: run.font_id,
                ids: run.glyphs.iter().map(|g| g.id).collect(),
                ascent: line.ascent,
                descent: line.descent,
            })
        });
        Self {
            font,
            size,
            width,
            spacing: 100,
            scale: win.scale_factor(),
            raster: None,
            glyphs,
            symbols: RefCell::default(),
        }
    }
}

struct Powerline {
    byte: usize,
    symbol: char,
    color: u32,
}

impl Powerline {
    fn paint(&self, cell: Bounds<Pixels>, win: &mut Window) {
        // Match GPUI's background edges even at fractional cell widths.
        let cell = Bounds::from_corners(
            win.pixel_snap_point(cell.origin),
            win.pixel_snap_point(cell.bottom_right()),
        );
        if self.symbol == '\u{e0a0}' {
            self.paint_branch(cell, win);
            return;
        }
        let (base, tip) = match self.symbol {
            '\u{e0b0}' | '\u{e0b1}' => (cell.left(), cell.right()),
            _ => (cell.right(), cell.left()),
        };
        let middle = cell.center().y;
        let mut path = PathBuilder::fill();
        path.move_to(point(base, cell.top()));
        path.line_to(point(tip, middle));
        path.line_to(point(base, cell.bottom()));
        if matches!(self.symbol, '\u{e0b1}' | '\u{e0b3}') {
            let inset = (tip - base) / 5.;
            path.line_to(point(base, cell.bottom() - cell.size.height / 10.));
            path.line_to(point(tip - inset, middle));
            path.line_to(point(base, cell.top() + cell.size.height / 10.));
        }
        path.close();
        if let Ok(path) = path.build() {
            win.paint_path(path, rgb(self.color));
        }
    }

    fn paint_branch(&self, cell: Bounds<Pixels>, win: &mut Window) {
        let w = cell.size.width;
        let h = cell.size.height;
        let left = cell.left() + w * 0.25;
        let right = cell.left() + w * 0.75;
        let join = cell.top() + h * 0.73;
        let dot = point(right, cell.top() + h * 0.3);
        let mut path = PathBuilder::stroke((w * 0.14).max(px(1.)));
        path.move_to(point(left, cell.top() + h * 0.08));
        path.line_to(point(left, cell.bottom() - h * 0.08));
        path.move_to(point(left, join));
        path.curve_to(point(right, cell.center().y), point(right, join));
        path.line_to(dot);
        if let Ok(path) = path.build() {
            win.paint_path(path, rgb(self.color));
        }
        let radius = w * 0.18;
        win.paint_quad(
            fill(
                Bounds::new(dot - point(radius, radius), size(radius * 2., radius * 2.)),
                rgb(self.color),
            )
            .corner_radii(radius),
        );
    }
}

// Store the terminal column for each UTF-8 byte in a mixed row and one
// sentinel for the right edge. ASCII rows can use byte offsets directly.
fn cell_columns(screen: &vt100::Screen, row: u16, line: &str) -> Vec<u16> {
    if line.is_ascii() {
        return Vec::new();
    }
    let mut columns = Vec::with_capacity(line.len() + 1);
    let mut col = 0;
    while columns.len() < line.len() {
        let Some(cell) = screen.cell(row, col) else {
            break;
        };
        // A hidden blinking glyph occupies one space per grid column.
        let bytes = if cell.blink() && line.as_bytes().get(columns.len()) == Some(&b' ') {
            1 + usize::from(cell.is_wide())
        } else {
            cell.contents().len().max(1)
        };
        columns.extend(std::iter::repeat_n(col, bytes));
        col += 1 + u16::from(cell.is_wide());
    }
    columns.push(col);
    columns
}

// Font fallback (especially Braille plots) can have a different advance
// from the terminal font. Move each cluster to its VT cell, retaining the
// shaper's offsets inside a cell. Never mutate the shared GPUI layout cache.
fn align_to_grid(line: &mut ShapedLine, columns: &[u16], width: Pixels) {
    let column = |byte: usize| columns.get(byte).map_or(byte, |col| usize::from(*col));
    let mut previous = None;
    let mut shift = px(0.);
    let mut runs = Vec::with_capacity(line.runs.len());
    for run in &line.runs {
        let mut glyphs = ShapedGlyphs::with_capacity(run.glyphs.len());
        for mut glyph in run.glyphs.iter().cloned() {
            let col = column(glyph.index);
            // Preserve visual ordering for bidirectional text.
            if previous.is_some_and(|last| col < last) {
                return;
            }
            if previous != Some(col) {
                shift = width * col as f32 - glyph.position.x;
                previous = Some(col);
            }
            glyph.position.x += shift;
            glyphs.push(glyph);
        }
        runs.push(ShapedRun {
            font_id: run.font_id,
            glyphs,
        });
    }
    **line = Arc::new(LineLayout {
        font_size: line.font_size,
        width: width * column(line.len()) as f32,
        ascent: line.ascent,
        descent: line.descent,
        runs,
        len: line.len(),
    });
}

impl Frame {
    fn paint(
        &self,
        bounds: Bounds<Pixels>,
        height: Pixels,
        faces: &Faces,
        face: Face,
        win: &mut Window,
        cx: &mut App,
    ) {
        let plain = self.palette.plain();
        let mut runs = self.runs.as_slice();
        let mut start = 0;
        let mut y = bounds.top();
        let mut shaping = symbols::Row::default();
        for (row_index, line) in self.text.split('\n').enumerate() {
            if y >= bounds.bottom() {
                break;
            }
            let end = start + line.len();
            let row = Bounds::new(point(bounds.left(), y), size(bounds.size.width, height));
            let (pieces, rest) =
                runs.split_at(runs.partition_point(|(range, _)| range.start < end));
            runs = rest;
            // A non-ASCII process name must not send all the surrounding
            // meters through the system shaper. Keep a complete line when
            // shaping to preserve combining marks, wide text and bidi order.
            if faces.font.features.is_calt_enabled() == Some(true)
                || !line.is_ascii()
                || face.underline
                || face.strike
                || faces.glyphs[0].is_none()
                || pieces.iter().any(|(_, style)| {
                    style.is_underlined() || faces.glyphs[index(*style)].is_none()
                })
            {
                let columns = self.columns.get(row_index).map_or(&[][..], Vec::as_slice);
                shaping.reset(line);
                for_each_run(start..end, pieces, plain, |range, style| {
                    let mut font = faces.font.clone();
                    if style.is_bold() {
                        font.weight = FontWeight::BOLD;
                    }
                    if style.is_italic() {
                        font.style = FontStyle::Italic;
                    }
                    let run = TextRun {
                        len: range.len(),
                        font,
                        color: rgb(style.foreground()).into(),
                        background_color: (style.background() != plain.background())
                            .then(|| rgb(style.background()).into()),
                        underline: (face.underline || style.is_underlined()).then_some(
                            UnderlineStyle {
                                thickness: px(1.),
                                ..Default::default()
                            },
                        ),
                        strikethrough: face.strike.then_some(StrikethroughStyle {
                            thickness: px(1.),
                            ..Default::default()
                        }),
                    };
                    shaping.push(run, columns, faces, win);
                });
                let mut shaped = shaping.shape(faces.size, win);
                align_to_grid(&mut shaped, columns, faces.width);
                let _ = shaped.paint_background(row.origin, height, TextAlign::Left, None, win, cx);
                for icon in &shaping.icons {
                    let origin = point(row.left() + shaped.x_for_index(icon.byte), y);
                    icon.paint(Bounds::new(origin, size(faces.width, height)), win);
                }
                if let Some(raster) = &faces.raster
                    && faces.font.features.is_calt_enabled() != Some(true)
                {
                    let mut raster = raster.borrow_mut();
                    let baseline =
                        y + (height - shaped.ascent - shaped.descent) / 2. + shaped.ascent;
                    for run in &shaped.runs {
                        for g in &run.glyphs {
                            let at = point(row.left() + g.position.x, baseline + g.position.y);
                            let byte = start + g.index;
                            let style = pieces
                                .iter()
                                .find(|(r, _)| r.contains(&byte))
                                .map_or(plain, |(_, s)| *s);
                            let ch = shaped.text[g.index..].chars().next().unwrap_or(' ');
                            // A per-character raster cannot reproduce a shaped
                            // cluster. Leave its glyphs to the system shaper.
                            let single = columns.is_empty()
                                || (g.index == 0 || columns[g.index - 1] != columns[g.index])
                                    && columns.get(g.index + ch.len_utf8()) != columns.get(g.index);
                            if g.is_emoji {
                                let _ = win.paint_emoji(at, run.font_id, g.id, faces.size);
                            } else if !ch.is_whitespace()
                                && !(single && raster.paint(ch, style, at, win))
                            {
                                let _ = win.paint_glyph(
                                    at,
                                    run.font_id,
                                    g.id,
                                    faces.size,
                                    rgb(style.foreground()).into(),
                                );
                            }
                        }
                    }
                    for_each_run(start..end, pieces, plain, |range, style| {
                        let left = shaped.x_for_index(range.start - start);
                        let right = shaped.x_for_index(range.end - start);
                        for (enabled, y) in [
                            (
                                face.underline || style.is_underlined(),
                                row.bottom() - px(2.),
                            ),
                            (face.strike, row.center().y),
                        ] {
                            if enabled {
                                win.paint_quad(fill(
                                    Bounds::new(
                                        point(row.left() + left, y),
                                        size(right - left, px(1.)),
                                    ),
                                    rgb(style.foreground()),
                                ));
                            }
                        }
                    });
                } else {
                    let _ = shaped.paint(row.origin, height, TextAlign::Left, None, win, cx);
                }
                start = end + 1;
                y += height;
                continue;
            }
            for (range, style) in pieces {
                if style.background() != plain.background() {
                    let origin = point(
                        bounds.left() + faces.width * (range.start - start) as f32,
                        y,
                    );
                    win.paint_quad(fill(
                        Bounds::new(origin, size(faces.width * range.len() as f32, height)),
                        rgb(style.background()),
                    ));
                }
            }
            win.paint_layer(row, |win| {
                for_each_run(start..end, pieces, plain, |range, style| {
                    let glyphs = faces.glyphs[index(style)].as_ref().unwrap();
                    let baseline =
                        y + (height - glyphs.ascent - glyphs.descent) / 2. + glyphs.ascent;
                    let color = rgb(style.foreground()).into();
                    let offset = range.start;
                    for (i, &byte) in self.text.as_bytes()[range].iter().enumerate() {
                        if let b'!'..=b'~' = byte {
                            let x = bounds.left() + faces.width * (offset + i - start) as f32;
                            if let Some(raster) = &faces.raster
                                && raster.borrow_mut().paint(
                                    char::from(byte),
                                    style,
                                    point(x, baseline),
                                    win,
                                )
                            {
                                continue;
                            }
                            let id = glyphs.ids[usize::from(byte - b' ')];
                            let _ = win.paint_glyph(
                                point(x, baseline),
                                glyphs.font,
                                id,
                                faces.size,
                                color,
                            );
                        }
                    }
                });
            });
            start = end + 1;
            y += height;
        }
        if let Some((row, col, shape, color)) = self.cursor {
            let x = bounds.left() + faces.width * f32::from(col);
            let y = bounds.top() + height * f32::from(row);
            let area = match shape {
                design::Cursor::Block => gpui_kit::outline(
                    Bounds::new(point(x, y), size(faces.width, height)),
                    rgb(color),
                    gpui_kit::BorderStyle::Solid,
                ),
                design::Cursor::Underline => fill(
                    Bounds::new(point(x, y + height - px(2.)), size(faces.width, px(2.))),
                    rgb(color),
                ),
                design::Cursor::Bar => {
                    fill(Bounds::new(point(x, y), size(px(2.), height)), rgb(color))
                }
            };
            win.paint_quad(area);
        }
    }
}

fn for_each_run(
    line: Range<usize>,
    runs: &[(Range<usize>, CellStyle)],
    plain: CellStyle,
    mut draw: impl FnMut(Range<usize>, CellStyle),
) {
    let mut offset = line.start;
    for (range, style) in runs {
        if offset < range.start {
            draw(offset..range.start, plain);
        }
        draw(range.clone(), *style);
        offset = range.end;
    }
    if offset < line.end {
        draw(offset..line.end, plain);
    }
}

#[cfg(test)]
pub(super) mod tests {
    #[cfg(any(windows, target_os = "linux"))]
    use super::{Appearance, Faces, TextRun, Window};
    use super::{align_to_grid, cell_columns};
    use gpui_kit::{
        FontId, GlyphId, LineLayout, ShapedGlyph, ShapedGlyphs, ShapedLine, ShapedRun, point, px,
    };
    use std::sync::Arc;

    #[gpui_kit::test]
    fn block_cursor_tracks_focus_without_changing_the_screen(cx: &mut gpui_kit::TestAppContext) {
        use super::{Appearance, CursorState, Display, Scheme, design::Cursor};
        cx.add_empty_window().update(|win, _| {
            let mut parser = vt100::Parser::new(1, 16, 0);
            parser.process(b"abc");
            let mut display = Display::default();
            let palette = Scheme::Dark.palette(0, 0, true);
            let mut appearance = Appearance::default();
            appearance.options.blink_cursor = true;
            let mut cursor = |parser: &vt100::Parser, state, blink_off| {
                display.hidden.set(blink_off);
                let _ = display.view(parser.screen(), state, &palette, None, &appearance, win);
                let frame = display.screen.as_ref().unwrap();
                (
                    frame.block,
                    frame.cursor.map(|(y, x, shape, _)| (y, x, shape)),
                )
            };
            let outline = (false, Some((0, 3, Cursor::Block)));
            assert_eq!(cursor(&parser, CursorState::Active, false), (true, None));
            assert_eq!(cursor(&parser, CursorState::Active, true), (false, None));
            assert_eq!(cursor(&parser, CursorState::Inactive, true), outline);
            assert_eq!(cursor(&parser, CursorState::Active, false), (true, None));
            assert_eq!(cursor(&parser, CursorState::Hidden, false), (false, None));
            parser.process(b"\x1b[?25l");
            assert_eq!(cursor(&parser, CursorState::Inactive, false), (false, None));
        });
    }

    #[test]
    fn fallback_graphs_leave_the_next_field_at_its_terminal_column() {
        let text = "│⣶⣶界e\u{301}│";
        let mut parser = vt100::Parser::new(1, 16, 0);
        parser.process(text.as_bytes());
        let columns = cell_columns(parser.screen(), 0, text);
        let mut line = ShapedLine::default();
        // Simulate a 14px graph font inside a 10px terminal. A CJK cell
        // occupies two columns and the accent shares its base's column.
        let mut glyphs = ShapedGlyphs::default();
        for ((index, _), x) in text.char_indices().zip([0., 10., 24., 38., 58., 60., 68.]) {
            glyphs.push(ShapedGlyph {
                id: GlyphId(1),
                position: point(px(x), px(0.)),
                index,
                is_emoji: false,
            });
        }
        *line = Arc::new(LineLayout {
            len: text.len(),
            width: px(78.),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs,
            }],
            ..Default::default()
        });
        let cached = line.clone();
        align_to_grid(&mut line, &columns, px(10.));
        let positions: Vec<_> = line.runs[0].glyphs.iter().map(|g| g.position.x).collect();
        assert_eq!(positions, [0., 10., 20., 30., 50., 52., 60.].map(px));
        assert_eq!(line.width(), px(70.));
        assert_eq!(cached.width(), px(78.));
    }

    #[cfg(any(windows, target_os = "linux"))]
    impl Appearance {
        pub(crate) fn check_ligatures(win: &Window, family: &str) {
            let text = "-> != ===X";
            let shape = |enabled| {
                let mut a = Self {
                    family: Some(family.to_owned().into()),
                    ..Default::default()
                };
                a.options.ligatures = enabled;
                let faces = Faces::new(a.font(), px(16.), win);
                let mut line = win.text_system().shape_line(
                    text.into(),
                    faces.size,
                    &[TextRun {
                        font: faces.font.clone(),
                        len: text.len(),
                        ..Default::default()
                    }],
                    None,
                );
                align_to_grid(&mut line, &[], faces.width);
                let glyphs: Vec<_> = line.runs.iter().flat_map(|run| run.glyphs.iter()).collect();
                assert_eq!(glyphs.last().unwrap().position.x, faces.width * 9.);
                assert_eq!(line.width(), faces.width * 10.);
                glyphs.iter().map(|g| g.id).collect::<Vec<_>>()
            };
            assert_ne!(
                shape(false),
                shape(true),
                "{family} must change the sample glyphs"
            );
            eprintln!("{family}: ligatures changed the glyphs and kept X in column 10");
        }
    }

    #[cfg(windows)]
    pub(in crate::terminal) fn check_monitor_columns(win: &Window) {
        let appearance = Appearance::default();
        let size = appearance.metrics().0.to_pixels(win.rem_size());
        let faces = Faces::new(appearance.font(), size, win);
        for count in [0, 7, 37, 80] {
            let text = format!("│{}{}│C0  42%│", " ".repeat(80 - count), "⣶".repeat(count));
            let mut parser = vt100::Parser::new(1, 120, 0);
            parser.process(text.as_bytes());
            let columns = cell_columns(parser.screen(), 0, &text);
            let runs = [TextRun {
                len: text.len(),
                font: faces.font.clone(),
                ..Default::default()
            }];
            let mut line = win.text_system().shape_line(text.into(), size, &runs, None);
            let before = line.width();
            align_to_grid(&mut line, &columns, faces.width);
            let positions = line.runs.iter().flat_map(|r| r.glyphs.iter());
            eprintln!(
                "DirectWrite: {count} graph cells, original width {before:?}, grid width {:?}",
                line.width()
            );
            let mut checked = 0;
            for glyph in positions {
                let expected = faces.width * f32::from(columns[glyph.index]);
                assert!((glyph.position.x - expected).abs() < px(0.01));
                checked += 1;
            }
            assert_eq!(checked, 90);
            assert_eq!(line.width(), faces.width * 90.);
        }
    }
}
