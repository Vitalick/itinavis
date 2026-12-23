//! GPUI's platform shaper still supplies the grid and fallback glyphs.
//! With smoothing off, snap outline coverage to device pixels.
use super::*;
use std::collections::HashMap;
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
};

static FONTS: LazyLock<fontdb::Database> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    fonts
});

struct Bitmap {
    origin: Point<Pixels>,
    size: Size<Pixels>,
    image: Arc<RenderImage>,
}

pub(super) struct Raster {
    ids: [Option<fontdb::ID>; 4],
    scale: f32,
    pixels: f32,
    context: ScaleContext,
    glyphs: HashMap<(usize, char, u32), Option<Bitmap>>,
}

impl Raster {
    pub(super) fn new(font: &Font, pixels: Pixels, scale: f32) -> Self {
        let ids = std::array::from_fn(|i| {
            let name = font.family.as_ref();
            let family = if name == "monospace" {
                fontdb::Family::Monospace
            } else {
                fontdb::Family::Name(name)
            };
            FONTS.query(&fontdb::Query {
                families: &[family],
                weight: fontdb::Weight(if i & 1 != 0 {
                    700
                } else {
                    font.weight.0 as u16
                }),
                style: if i & 2 != 0 || font.style == FontStyle::Italic {
                    fontdb::Style::Italic
                } else {
                    fontdb::Style::Normal
                },
                ..Default::default()
            })
        });
        Self {
            ids,
            scale,
            pixels: f32::from(pixels) * scale,
            context: ScaleContext::new(),
            glyphs: HashMap::new(),
        }
    }

    fn rasterize(&mut self, style: usize, ch: char, color: u32) -> Option<Bitmap> {
        let id = self.ids[style]?;
        let image = FONTS.with_face_data(id, |data, idx| {
            let font = FontRef::from_index(data, idx as usize)?;
            let glyph = font.charmap().map(ch);
            if glyph == 0 {
                return None;
            }
            let mut scaler = self
                .context
                .builder(font)
                .size(self.pixels)
                .hint(true)
                .build();
            Render::new(&[Source::Outline]).render(&mut scaler, glyph)
        })??;
        let p = image.placement;
        if p.width == 0 || p.height == 0 {
            return None;
        }
        let [b, g, r, _] = color.to_le_bytes();
        let data = image::RgbaImage::from_fn(p.width, p.height, |x, y| {
            if image.data[(y * p.width + x) as usize] >= 128 {
                image::Rgba([b, g, r, 255])
            } else {
                image::Rgba([0; 4])
            }
        });
        let unit = |v: f32| px(v / self.scale);
        Some(Bitmap {
            origin: point(unit(p.left as f32), unit(-p.top as f32)),
            size: size(unit(p.width as f32), unit(p.height as f32)),
            image: Arc::new(RenderImage::new(vec![image::Frame::new(data)])),
        })
    }

    pub(super) fn paint(
        &mut self,
        ch: char,
        style: CellStyle,
        at: Point<Pixels>,
        win: &mut Window,
    ) -> bool {
        let key = (index(style), ch, style.foreground());
        if !self.glyphs.contains_key(&key) {
            if self.glyphs.len() >= 1024 {
                self.glyphs.clear();
            }
            let glyph = self.rasterize(key.0, key.1, key.2);
            self.glyphs.insert(key, glyph);
        }
        let Some(glyph) = &self.glyphs[&key] else {
            return false;
        };
        let area = Bounds::new(win.pixel_snap_point(at) + glyph.origin, glyph.size);
        win.paint_image(
            area,
            area,
            Default::default(),
            glyph.image.clone(),
            0,
            false,
        )
        .is_ok()
    }
}
