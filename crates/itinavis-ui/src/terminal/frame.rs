//! A terminal is already laid out on a fixed grid. For a compatible face,
//! resolve its printable ASCII glyphs once instead of shaping every changed
//! number, space and coloured meter in a full-screen application.
use super::*;
use itinavis_terminal::Style as CellStyle;
use std::{ops::Range, rc::Rc};

#[derive(Default)]
pub(super) struct Display {
    screen: Option<Rc<Frame>>,
    faces: Option<Rc<Faces>>,
}

struct Frame {
    size: (u16, u16),
    offset: usize,
    connected: bool,
    selected: Option<Selection>,
    palette: Palette,
    text: SharedString,
    runs: Vec<(Range<usize>, CellStyle)>,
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

    pub(super) fn view(
        &mut self,
        screen: &vt100::Screen,
        connected: bool,
        palette: &Palette,
        selected: Option<Selection>,
        appearance: &Appearance,
        window: &Window,
    ) -> Div {
        if self.screen.as_ref().is_none_or(|old| {
            old.size != screen.size()
                || old.offset != screen.scrollback()
                || old.connected != connected
                || old.selected != selected
                || &old.palette != palette
        }) {
            let (text, runs) = palette.render_selected(screen, connected, selected);
            self.screen = Some(Rc::new(Frame {
                size: screen.size(),
                offset: screen.scrollback(),
                connected,
                selected,
                palette: palette.clone(),
                text: text.into(),
                runs,
            }));
        }
        let frame = self.screen.as_ref().unwrap();
        let styled = || styled_text(frame.text.clone(), &frame.runs, palette, appearance);
        if appearance.face.underline || appearance.face.strike {
            return styled();
        }
        let (size, height) = appearance.metrics();
        let size = size.to_pixels(window.rem_size());
        let height = height.to_pixels(window.rem_size());
        let font = appearance.font();
        if self
            .faces
            .as_ref()
            .is_none_or(|f| f.font != font || f.size != size)
        {
            self.faces = Some(Rc::new(Faces::new(font, size, window)));
        }
        let faces = self.faces.as_ref().unwrap();
        if faces.glyphs[0].is_none() {
            return styled();
        }
        let frame = frame.clone();
        let faces = faces.clone();
        div().overflow_hidden().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, win, cx| frame.paint(bounds, height, &faces, win, cx),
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
    glyphs: [Option<Glyphs>; 4],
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
            .unwrap_or_default();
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
            if width <= px(0.)
                || run.glyphs.len() != sample.len()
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
            glyphs,
        }
    }
}

impl Frame {
    fn paint(
        &self,
        bounds: Bounds<Pixels>,
        height: Pixels,
        faces: &Faces,
        win: &mut Window,
        cx: &mut App,
    ) {
        let plain = self.palette.plain();
        let mut runs = self.runs.as_slice();
        let mut start = 0;
        let mut y = bounds.top();
        let mut shaped_runs = Vec::new();
        for line in self.text.split('\n') {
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
                || pieces.iter().any(|(_, style)| {
                    style.is_underlined() || faces.glyphs[index(*style)].is_none()
                })
            {
                shaped_runs.clear();
                for_each_run(start..end, pieces, plain, |range, style| {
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
                        underline: style.is_underlined().then_some(UnderlineStyle {
                            thickness: px(1.),
                            ..Default::default()
                        }),
                        strikethrough: None,
                    });
                });
                let shaped = win.text_system().shape_line(
                    line.to_owned().into(),
                    faces.size,
                    &shaped_runs,
                    None,
                );
                let _ = shaped.paint_background(row.origin, height, TextAlign::Left, None, win, cx);
                let _ = shaped.paint(row.origin, height, TextAlign::Left, None, win, cx);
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
