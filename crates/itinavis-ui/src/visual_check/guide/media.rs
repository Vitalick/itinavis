//! Assemble lossless animations and close-ups from the original 1x frames.
use super::*;
use image::imageops::crop_imm;

// Draw a narrow diagonal rule between two 1x renders of the same workspace.
// Only the two edges of the rule are antialiased. All UI pixels stay at 1x.
fn overview(mut dark: image::RgbaImage, light: image::RgbaImage) -> image::RgbaImage {
    assert_eq!(dark.dimensions(), light.dimensions());
    let (width, height) = dark.dimensions();
    // Both the SSH terminal and SFTP pane must follow the application theme.
    for (x, y) in [(width / 3, height * 3 / 4), (width * 3 / 4, height * 3 / 4)] {
        assert!(dark.get_pixel(x, y)[0] < 100);
        assert!(light.get_pixel(x, y)[0] > 170);
    }
    let (w, h) = ((width - 1) as f32, (height - 1) as f32);
    let length = w.hypot(h);
    for (x, y, pixel) in dark.enumerate_pixels_mut() {
        // Signed distance to the line from the top right to the bottom left.
        let offset = ((x as f32 - w) * h + y as f32 * w) / length;
        if offset > 0. {
            *pixel = *light.get_pixel(x, y);
        }
        let coverage = (2. - offset.abs()).clamp(0., 1.);
        if coverage > 0. {
            for (channel, ink) in pixel.0.iter_mut().zip([105., 112., 255., 255.]) {
                *channel = (f32::from(*channel) * (1. - coverage) + ink * coverage).round() as u8;
            }
        }
    }
    dark
}

#[test]
#[ignore = "Run after both capture tests with testing/docker/Test-Guide.ps1"]
fn guide_media() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/guide");
    let dest = root.join("images");
    fs::create_dir_all(&dest).unwrap();
    for lang in ["en", "ru"] {
        let load = |name: &str| {
            let frame = image::open(root.join(lang).join(format!("{name}.png")))
                .unwrap()
                .into_rgba8();
            if name != "overview-light" {
                let samples = frame.pixels().step_by(101);
                let count = samples.len();
                let dark = samples.filter(|p| p[0].max(p[1]).max(p[2]) < 128).count();
                assert!(dark * 2 > count, "Expected dark {lang}/{name}");
            }
            frame
        };
        let asset = |name: &str| dest.join(format!("{name}-{lang}.png"));
        overview(load("overview-dark"), load("overview-light"))
            .save(asset("overview"))
            .unwrap();
        let animate = |path: &Path, timings: &[(&str, u16)]| {
            let frames: Vec<_> = timings.iter().map(|&(name, ms)| (load(name), ms)).collect();
            super::super::animation::animate(path, &frames);
        };
        animate(
            &asset("sftp-copy-demo"),
            &[
                ("select", 1500),
                ("review", 2100),
                ("copy-0", 500),
                ("copy-1", 500),
                ("copy-2", 500),
                ("copy-3", 800),
                ("copy-4", 500),
                ("copy-5", 500),
                ("copy-6", 500),
                ("copied", 2400),
            ],
        );
        animate(
            &asset("preview-demo"),
            &[
                ("preview-selection", 1300),
                ("preview-file", 2100),
                ("preview-next", 2100),
                ("preview-closed", 1100),
            ],
        );
        animate(
            &asset("linked-demo"),
            &[
                ("linked-start", 2100),
                ("linked-files", 2100),
                ("linked-parent", 1450),
                ("linked-confirm", 2400),
                ("linked-terminal", 2800),
            ],
        );
        load("preview-file").save(asset("preview")).unwrap();
        load("linked-terminal").save(asset("linked")).unwrap();
        animate(
            &asset("hostname-demo"),
            &[
                ("terminals", 1000),
                ("recipients", 2600),
                ("draft", 1800),
                ("hostname", 3000),
            ],
        );
        animate(
            &asset("direct-demo"),
            &[
                ("hostname", 1100),
                ("direct", 1200),
                ("direct-p", 350),
                ("direct-w", 350),
                ("direct-d", 1650),
                ("paused", 2000),
            ],
        );
        animate(
            &asset("parameter-demo"),
            &[
                ("parameter-start", 1200),
                ("parameter-prompt", 1400),
                ("parameter-filled", 1800),
                ("parameter-result", 2600),
            ],
        );
        load("parameter-filled").save(asset("parameter")).unwrap();
        animate(
            &asset("batch-demo"),
            &[
                ("batch-open", 1100),
                ("batch-preview", 2200),
                ("batch-renamed", 1900),
                ("batch-restored", 1800),
            ],
        );
        animate(
            &asset("space-demo"),
            &[
                ("space-root", 2300),
                ("space-video", 1900),
                ("space-originals", 1900),
                ("space-video", 1000),
                ("space-return", 900),
            ],
        );
        animate(
            &asset("queue-demo"),
            &[
                ("queue-start", 1900),
                ("queue-first", 1700),
                ("queue-limit", 1900),
                ("queue-applied", 2000),
            ],
        );
        load("file-search").save(asset("file-search")).unwrap();
        load("batch-preview").save(asset("batch")).unwrap();
        load("space-root").save(asset("space")).unwrap();
        load("queue-applied").save(asset("queue")).unwrap();
        load("copy-3").save(asset("sftp-copy")).unwrap();
        load("hostname").save(asset("hostname")).unwrap();
        let detail = |src: &str, name: &str, x, y, w, h| {
            crop_imm(&load(src), x, y, w, h)
                .to_image()
                .save(asset(name))
                .unwrap();
        };
        detail(
            "about",
            "update-check",
            268,
            51,
            624,
            if lang == "en" { 215 } else { 235 },
        );
        detail("recipients", "recipients", 32, 144, 610, 328);
        detail(
            "active",
            "active",
            if lang == "en" { 131 } else { 144 },
            149,
            512,
            278,
        );
        detail("paused", "paused", 32, 400, 625, 72);
        load("direct").save(asset("direct")).unwrap();
    }
}
