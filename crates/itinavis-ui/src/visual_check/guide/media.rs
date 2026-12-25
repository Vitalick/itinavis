//! Assemble lossless animations and close-ups from the original 1x frames.
use super::*;
use image::imageops::crop_imm;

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
        let animate = |path: &Path, timings: &[(&str, u16)]| {
            let frames: Vec<_> = timings.iter().map(|&(name, ms)| (load(name), ms)).collect();
            super::super::animation::animate(path, &frames);
        };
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
