use image::{AnimationDecoder, RgbaImage, codecs::png::PngDecoder, imageops::crop_imm};
use std::{
    fs,
    io::{BufReader, BufWriter},
    path::Path,
};

pub(super) fn animate(path: &Path, frames: &[(RgbaImage, u16)]) {
    let first = &frames[0].0;
    let (w, h) = first.dimensions();
    let mut enc = png::Encoder::new(BufWriter::new(fs::File::create(path).unwrap()), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_animated(frames.len() as u32, 0).unwrap();
    let mut out = enc.write_header().unwrap();
    out.set_frame_delay(frames[0].1, 1000).unwrap();
    out.write_image_data(first).unwrap();

    // A transfer usually changes only a few rows. Keep the rest of the
    // previous frame intact and send only the bounding box of the change.
    let mut prev = first;
    for (next, ms) in &frames[1..] {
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
        out.set_frame_delay(*ms, 1000).unwrap();
        let mut delta = crop_imm(next, x0, y0, x1 - x0, y1 - y0).to_image();
        // A moving divider changes text on both sides of a mostly static
        // background. Transparent skips preserve its texture between frames.
        if delta.pixels().all(|p| p[3] == 255) {
            out.set_blend_op(png::BlendOp::Over).unwrap();
            for (x, y, p) in delta.enumerate_pixels_mut() {
                if p == prev.get_pixel(x0 + x, y0 + y) {
                    *p = image::Rgba([0; 4]);
                }
            }
        } else {
            out.set_blend_op(png::BlendOp::Source).unwrap();
        }
        out.write_image_data(&delta).unwrap();
        prev = next;
    }
    out.finish().unwrap();

    // Verify offsets and blending against the original rendered frames.
    let decoder = PngDecoder::new(BufReader::new(fs::File::open(path).unwrap())).unwrap();
    let mut decoded = decoder.apng().unwrap().into_frames();
    for (i, (source, _)) in frames.iter().enumerate() {
        let frame = decoded.next().unwrap().unwrap();
        assert!(frame.buffer() == source, "incorrect frame: {i}");
    }
    assert!(decoded.next().is_none());
}
