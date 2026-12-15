use image::codecs::ico::{IcoEncoder, IcoFrame};
use std::{env, error::Error, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let packaging = std::path::Path::new(file!()).parent().unwrap();
    for name in ["itinavis.ico", "itinavis.rc"] {
        println!("cargo::rerun-if-changed={}", packaging.join(name).display());
    }
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }

    // The ICO contains individually drawn PNGs. Desaturate each at its native
    // resolution to keep small icons crisp and preserve any alpha channel.
    let ico = include_bytes!("itinavis.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut frames = Vec::with_capacity(count);
    let (entries, _) = ico[6..6 + 16 * count].as_chunks::<16>();
    for entry in entries {
        let length = u32::from_le_bytes(entry[8..12].try_into()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into()?) as usize;
        let image = image::load_from_memory_with_format(
            &ico[offset..offset + length],
            image::ImageFormat::Png,
        )?
        .grayscale()
        .into_rgba8();
        frames.push(IcoFrame::as_png(
            &image,
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )?);
    }

    // Keep both files together so resource compilers resolve the helper icon
    // in this package's build directory, including when cross-compiling.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    IcoEncoder::new(fs::File::create(out.join("itinavis.ico"))?).encode_images(&frames)?;
    let rc = out.join("itinavis.rc");
    fs::write(&rc, include_str!("itinavis.rc"))?;
    embed_resource::compile(rc, embed_resource::ParamsIncludeDirs([out])).manifest_required()?;
    Ok(())
}
