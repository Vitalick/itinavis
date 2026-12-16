// GPUI Kit expects each Windows host, including UI test executables, to
// supply its own manifest for Common Controls v6 and per-monitor DPI.
fn main() -> Result<(), embed_resource::CompilationResult> {
    let desktop = std::env::var("CARGO_PKG_NAME").unwrap() == "itinavis-ui";
    if desktop {
        title_icon();
    }
    println!("cargo::rerun-if-changed=../../packaging/itinavis.rc");
    println!("cargo::rerun-if-changed=../../packaging/itinavis-ui.rc");
    println!("cargo::rerun-if-changed=../../packaging/itinavis.manifest");
    embed_resource::compile_for_everything(
        "../../packaging/itinavis-ui.rc",
        embed_resource::ParamsMacrosAndIncludeDirs(
            desktop.then_some("ITINAVIS_DESKTOP"),
            ["../../packaging"],
        ),
    )
    .manifest_required()
}

fn title_icon() {
    println!("cargo::rerun-if-changed=../../packaging/itinavis.ico");
    // The title bar uses the same artwork on every platform. Decode the
    // embedded PNG directly since some ICO readers require RGBA even for RGB.
    let ico = include_bytes!("itinavis.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let entry = ico[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(count)
        .find(|e| e[0] == 64 && e[1] == 64)
        .expect("64px application icon");
    let field = |i| u32::from_le_bytes(entry[i..i + 4].try_into().unwrap()) as usize;
    let png = &ico[field(12)..][..field(8)];
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("title.png"), png).expect("write title icon");
}
