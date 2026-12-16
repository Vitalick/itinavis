// Only the desktop application uses the full-color icon.
fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo::rerun-if-changed=../../packaging/itinavis.ico");
    println!("cargo::rerun-if-changed=../../packaging/itinavis.rc");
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

    embed_resource::compile(
        "../../packaging/itinavis.rc",
        embed_resource::ParamsIncludeDirs(["../../packaging"]),
    )
    .manifest_required()
}
