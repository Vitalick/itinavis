//! Assemble lossless animations and close-ups from the original 1x frames.
use super::*;
use image::{AnimationDecoder, RgbaImage, codecs::png::PngDecoder, imageops::crop_imm};
use std::io::{BufReader, BufWriter};

fn animate(path: &Path, frames: &[(&str, u16)], load: impl Fn(&str) -> RgbaImage) {
    let first = load(frames[0].0);
    let (w, h) = first.dimensions();
    let mut enc = png::Encoder::new(BufWriter::new(fs::File::create(path).unwrap()), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_animated(frames.len() as u32, 0).unwrap();
    let mut out = enc.write_header().unwrap();
    out.set_frame_delay(frames[0].1, 1000).unwrap();
    out.write_image_data(&first).unwrap();

    // A transfer usually changes only a few rows. Keep the rest of the
    // previous frame intact and send only the bounding box of the change.
    let mut prev = first;
    for &(name, ms) in &frames[1..] {
        let next = load(name);
        assert_eq!(next.dimensions(), (w, h));
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (x, y, p) in next.enumerate_pixels() {
            if p != prev.get_pixel(x, y) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        if x1 == 0 {
            (x0, y0, x1, y1) = (0, 0, 1, 1);
        }
        out.reset_frame_position().unwrap();
        out.set_frame_dimension(x1 - x0, y1 - y0).unwrap();
        out.set_frame_position(x0, y0).unwrap();
        out.set_frame_delay(ms, 1000).unwrap();
        out.write_image_data(&crop_imm(&next, x0, y0, x1 - x0, y1 - y0).to_image())
            .unwrap();
        prev = next;
    }
    out.finish().unwrap();

    // Verify that a decoder reassembles every partial frame at the correct
    // offset, including on renderers that use the default source blend.
    let decoder = PngDecoder::new(BufReader::new(fs::File::open(path).unwrap())).unwrap();
    let mut decoded = decoder.apng().unwrap().into_frames();
    for &(name, _) in frames {
        let frame = decoded.next().unwrap().unwrap();
        assert!(frame.buffer() == &load(name), "incorrect frame: {name}");
    }
    assert!(decoded.next().is_none());
}

#[test]
#[ignore = "Run after both capture tests with testing/docker/Test-Guide.ps1"]
fn guide_media() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/guide");
    let dest = root.join("images");
    fs::create_dir_all(&dest).unwrap();
    for lang in ["en", "ru"] {
        let load = |name: &str| {
            image::open(root.join(lang).join(format!("{name}.png")))
                .unwrap()
                .into_rgba8()
        };
        let asset = |name: &str| dest.join(format!("{name}-{lang}.png"));
        animate(
            &asset("copy-demo"),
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
            load,
        );
        animate(
            &asset("hostname-demo"),
            &[
                ("terminals", 1000),
                ("recipients", 2600),
                ("draft", 1800),
                ("hostname", 3000),
            ],
            load,
        );
        load("copy-3").save(asset("copy")).unwrap();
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
