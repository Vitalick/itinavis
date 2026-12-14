//! A quiet, stationary mesh behind the file list. Layout and text rendering
//! remain native; only the background is sampled into a texture.
use gpui_kit::{
    App, AppContext, Context, Hsla, Pixels, RenderImage, Size, Task, Window,
    component::ActiveTheme, px,
};
use image::{Frame, RgbaImage};
use rand::{Rng, RngExt, SeedableRng, rngs::SmallRng};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
struct Surface {
    width: u32,
    height: u32,
    base: Hsla,
    dark: bool,
}

impl Surface {
    fn new(size: Size<Pixels>, scale: f32, base: Hsla, dark: bool) -> Self {
        // Keep native grain at normal sizes. Bound the allocation on 4K/8K
        // displays while retaining the pane aspect ratio.
        let w = f32::from(size.width) * scale;
        let h = f32::from(size.height) * scale;
        let factor = (1536. / w.max(h)).min(1.);
        Self {
            width: (w * factor).round().max(1.) as u32,
            height: (h * factor).round().max(1.) as u32,
            base,
            dark,
        }
    }

    fn raster(self, seed: u64) -> RgbaImage {
        let mut rng = SmallRng::seed_from_u64(seed);
        let (w, h) = (self.width as usize, self.height as usize);
        let base = self.base.to_rgb();
        // Deltas in sRGB steps. The first lobe is the sail icon's #5961f0
        // mixed with the canvas. Sand, sage and a cool shadow balance it.
        let colors = if self.dark {
            [
                [6., 7., 20.],
                [15., 10., 5.],
                [3., 11., 10.],
                [-5., -5., -4.],
            ]
        } else {
            [
                [-21., -20., -2.],
                [-2., -10., -19.],
                [-16., -6., -11.],
                [-8., -8., -7.],
            ]
        };
        let mut pixels = vec![0u8; w * h * 4];
        // Gaussian weights are separable. Compute the exponentials only once
        // per axis rather than for every pixel of each glow.
        let mut xs = vec![[0.; 4]; w];
        let mut ys = vec![[0.; 4]; h];
        for (i, (x, y, radius)) in [
            (0.12, 0.22, 0.31),
            (0.80, 0.80, 0.32),
            (0.91, 0.08, 0.24),
            (0.21, 0.94, 0.25),
        ]
        .into_iter()
        .enumerate()
        {
            let jitter = rng.random_range(0.90..1.10);
            for (axis, center) in [(&mut xs, x), (&mut ys, y)] {
                let center = center + rng.random_range(-0.085..0.085);
                let extent = axis.len() as f32;
                let sigma = (0.65 * extent + 0.35 * w.min(h) as f32) * radius * jitter;
                for (pos, weights) in axis.iter_mut().enumerate() {
                    let dist = (pos as f32 - center * extent) / sigma;
                    weights[i] = (-0.5 * dist * dist).exp();
                }
            }
        }
        let base = [base.b * 255., base.g * 255., base.r * 255.];
        for (row, y) in pixels.chunks_exact_mut(w * 4).zip(ys) {
            for (pixel, x) in row.as_chunks_mut::<4>().0.iter_mut().zip(&xs) {
                let (a, b, c, d) = (x[0] * y[0], x[1] * y[1], x[2] * y[2], x[3] * y[3]);
                // A shared luminance dither of about one step suppresses bands
                // without adding coloured speckles. RenderImage expects BGRA.
                let grain = (rng.next_u32() >> 24) as f32 / 128. - 0.5;
                for channel in 0..3 {
                    let j = 2 - channel;
                    pixel[channel] = (base[channel]
                        + a * colors[0][j]
                        + b * colors[1][j]
                        + c * colors[2][j]
                        + d * colors[3][j]
                        + grain) as u8;
                }
                pixel[3] = 255;
            }
        }
        RgbaImage::from_raw(self.width, self.height, pixels).unwrap()
    }
}

#[derive(Default)]
struct Aura {
    request: Option<Surface>,
    image: Option<Arc<RenderImage>>,
    pending: Option<Task<()>>,
}

impl Aura {
    fn clear(&mut self, cx: &mut App) {
        if let Some(image) = self.image.take() {
            cx.drop_image(image, None);
        }
    }

    fn request(&mut self, surface: Surface, cx: &mut Context<Self>) {
        if self.request == Some(surface) {
            return;
        }
        if self
            .request
            .is_some_and(|s| s.base != surface.base || s.dark != surface.dark)
        {
            self.clear(cx);
        }
        self.request = Some(surface);
        let resizing = self.image.is_some();
        self.pending = Some(cx.spawn(async move |owner, cx| {
            static SEED: OnceLock<u64> = OnceLock::new();
            let seed = *SEED.get_or_init(rand::random);
            // Coalesce splitter movements; stretch the existing texture until
            // the new one is ready. Cancelling this task drops stale results.
            let delay = if resizing { 85 } else { 16 };
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let image = cx
                .background_spawn(async move {
                    Arc::new(RenderImage::new(vec![Frame::new(surface.raster(seed))]))
                })
                .await;
            let _ = owner.update(cx, |state, cx| {
                if state.request == Some(surface) {
                    state.clear(cx);
                    state.image = Some(image);
                    cx.notify();
                }
            });
        }));
    }
}

pub(super) fn background(
    size: Size<Pixels>,
    win: &mut Window,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    if size.width <= px(0.) || size.height <= px(0.) {
        return None;
    }
    let surface = Surface::new(
        size,
        win.scale_factor(),
        cx.theme().background,
        cx.theme().is_dark(),
    );
    // Lifetime follows visible listings; closed and background tabs don't
    // retain a full-size texture or a renderer atlas slot.
    let state = win.use_keyed_state("file-pane-aura", cx, |_, cx| {
        cx.on_release(Aura::clear).detach();
        Aura::default()
    });
    state.update(cx, |state, cx| {
        state.request(surface, cx);
        state.image.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::Surface;
    use gpui_kit::{px, rgb, size};
    #[test]
    fn aura_changes_only_with_seed_size_or_theme_and_respects_dpi() {
        let logical = size(px(204.), px(128.));
        for (base, dark) in [(0xffffff, false), (0x1d1e20, true)] {
            let surface = Surface::new(logical, 1.5, rgb(base).into(), dark);
            let image = surface.raster(12);
            assert_eq!(image.dimensions(), (306, 192));
            assert_eq!(surface.raster(12), image);
            let variant = surface.raster(13);
            let mut delta = 0u32;
            for (a, b) in image.pixels().zip(variant.pixels()) {
                for channel in 0..3 {
                    assert!(if dark {
                        (20..=58).contains(&a[channel])
                    } else {
                        a[channel] >= 225
                    });
                    delta += a[channel].abs_diff(b[channel]) as u32;
                }
                assert_eq!(a[3], 255);
            }
            assert!(delta > 0 && delta < 306 * 192 * 3 * 8);
            let blue = image.get_pixel(38, 42);
            let warm = image.get_pixel(245, 154);
            assert!(blue[0] > blue[2] + 6 && warm[2] > warm[0] + 4);
            let large = Surface::new(size(px(7680.), px(4320.)), 2., surface.base, dark);
            assert_eq!((large.width, large.height), (1536, 864));
        }
    }
}
