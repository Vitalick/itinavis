//! A terminal is already laid out on a fixed grid. For a compatible face,
//! resolve its printable ASCII glyphs once instead of shaping every changed
//! number, space and coloured meter in a full-screen application.
mod aliased;
use super::*;
use gpui_kit::{LineLayout, ShapedGlyphs, ShapedLine, ShapedRun, StrikethroughStyle};
use itinavis_terminal::Style as CellStyle;
use std::cell::RefCell;
use std::{ops::Range, rc::Rc};

#[derive(Default)]
pub(super) struct Display {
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

    pub(super) fn view(
        &mut self,
        screen: &vt100::Screen,
        connected: bool,
        palette: &Palette,
        selected: Option<Selection>,
        appearance: &Appearance,
        window: &Window,
    ) -> Div {
        let options = &appearance.options;
        let mut palette = palette.clone();
        let hidden = self.hidden.get();
        palette.set_blink_hidden(hidden);
        let visible = connected && !screen.hide_cursor() && screen.scrollback() == 0;
        let show = visible && !(options.blink_cursor && hidden);
        let cursor = (show && options.cursor != design::Cursor::Block).then(|| {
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
                || old.block != (show && options.cursor == design::Cursor::Block)
                || old.selected != selected
                || old.palette != palette
        }) {
            let block = show && options.cursor == design::Cursor::Block;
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
        let size = size.to_pixels(window.rem_size());
        let height = height.to_pixels(window.rem_size());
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
    powerline: [[bool; 4]; 4],
}

const POWERLINE: &str = "\u{e0b0}\u{e0b1}\u{e0b2}\u{e0b3}";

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
        let mut powerline = [[false; 4]; 4];
        let glyphs = std::array::from_fn(|i| {
            let mut font = font.clone();
            if i & 1 != 0 {
                font.weight = FontWeight::BOLD;
            }
            if i & 2 != 0 {
                font.style = FontStyle::Italic;
            }
            let id = system.resolve_font(&font);
            let mut runs = [TextRun {
                len: POWERLINE.len(),
                font,
                ..Default::default()
            }];
            // A missing glyph can have a valid advance (DirectWrite).
            // Only keep real glyphs from the chosen face.
            let symbols = system.shape_line(POWERLINE.into(), size, &runs, None);
            for run in symbols.runs.iter().filter(|run| run.font_id == id) {
                for glyph in &run.glyphs {
                    if glyph.id != GlyphId(0) {
                        powerline[i][glyph.index / '\u{e0b0}'.len_utf8()] = true;
                    }
                }
            }
            runs[0].len = sample.len();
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
            powerline,
        }
    }
}

struct Separator {
    byte: usize,
    symbol: char,
    color: u32,
}

impl Separator {
    fn paint(&self, cell: Bounds<Pixels>, win: &mut Window) {
        // Match GPUI's background edges even at fractional cell widths.
        let cell = Bounds::from_corners(
            win.pixel_snap_point(cell.origin),
            win.pixel_snap_point(cell.bottom_right()),
        );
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
}

fn reserve_separators(
    line: &str,
    range: Range<usize>,
    supported: [bool; 4],
    color: u32,
    text: &mut String,
    separators: &mut Vec<Separator>,
) {
    let start = range.start;
    for (offset, symbol) in line[range].char_indices() {
        if !matches!(symbol, '\u{e0b0}'..='\u{e0b3}')
            || supported[symbol as usize - '\u{e0b0}' as usize]
        {
            continue;
        }
        let byte = start + offset;
        // A figure space reserves the cell and keeps the UTF-8 byte
        // offsets used by GPUI backgrounds and the VT column map.
        text.replace_range(byte..byte + symbol.len_utf8(), "\u{2007}");
        separators.push(Separator {
            byte,
            symbol,
            color,
        });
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
        let mut shaped_runs = Vec::new();
        let mut separators = Vec::new();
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
            if !line.is_ascii()
                || face.underline
                || face.strike
                || faces.glyphs[0].is_none()
                || pieces.iter().any(|(_, style)| {
                    style.is_underlined() || faces.glyphs[index(*style)].is_none()
                })
            {
                shaped_runs.clear();
                let mut text = line.to_owned();
                for_each_run(start..end, pieces, plain, |range, style| {
                    reserve_separators(
                        line,
                        range.start - start..range.end - start,
                        faces.powerline[index(style)],
                        style.foreground(),
                        &mut text,
                        &mut separators,
                    );
                    let mut font = faces.font.clone();
                    if style.is_bold() {
                        font.weight = FontWeight::BOLD;
                    }
                    if style.is_italic() {
                        font.style = FontStyle::Italic;
                    }
                    shaped_runs.push(TextRun {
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
                    });
                });
                let mut shaped =
                    win.text_system()
                        .shape_line(text.into(), faces.size, &shaped_runs, None);
                let columns = self.columns.get(row_index).map_or(&[][..], Vec::as_slice);
                align_to_grid(&mut shaped, columns, faces.width);
                let _ = shaped.paint_background(row.origin, height, TextAlign::Left, None, win, cx);
                for separator in separators.drain(..) {
                    let origin = point(row.left() + shaped.x_for_index(separator.byte), y);
                    separator.paint(Bounds::new(origin, size(faces.width, height)), win);
                }
                if let Some(raster) = &faces.raster {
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
                            if g.is_emoji {
                                let _ = win.paint_emoji(at, run.font_id, g.id, faces.size);
                            } else if !ch.is_whitespace() && !raster.paint(ch, style, at, win) {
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
            let area = if shape == design::Cursor::Underline {
                Bounds::new(point(x, y + height - px(2.)), size(faces.width, px(2.)))
            } else {
                Bounds::new(point(x, y), size(px(2.), height))
            };
            win.paint_quad(fill(area, rgb(color)));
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
    #[cfg(windows)]
    use super::{Appearance, Faces, TextRun, Window};
    use super::{align_to_grid, cell_columns, reserve_separators};
    use gpui_kit::{
        FontId, GlyphId, LineLayout, ShapedGlyph, ShapedGlyphs, ShapedLine, ShapedRun, point, px,
    };
    use std::sync::Arc;

    #[test]
    fn powerline_fallback_preserves_columns_and_supported_glyphs() {
        let line = "界e\u{301}\u{e0b0}\u{e0b1}\u{e0b2}\u{e0b3}\u{e0b4}X";
        let mut parser = vt100::Parser::new(1, 16, 0);
        parser.process(line.as_bytes());
        let columns = cell_columns(parser.screen(), 0, line);
        let mut text = line.to_owned();
        let mut separators = Vec::new();
        let start = line.find('\u{e0b0}').unwrap();
        reserve_separators(
            line,
            start..line.len(),
            [false, true, false, false],
            0x123456,
            &mut text,
            &mut separators,
        );
        assert_eq!(text, "界e\u{301}\u{2007}\u{e0b1}\u{2007}\u{2007}\u{e0b4}X");
        assert_eq!(text.find('X'), line.find('X'));
        let cells: Vec<_> = separators
            .iter()
            .map(|s| (columns[s.byte], s.symbol, s.color))
            .collect();
        assert_eq!(
            cells,
            [
                (3, '\u{e0b0}', 0x123456),
                (5, '\u{e0b2}', 0x123456),
                (6, '\u{e0b3}', 0x123456)
            ]
        );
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
