//! A bounded preview process using the standard viewer protocol.
use std::io;

mod render;
mod sample;
#[cfg(test)]
mod tests;

fn main() -> io::Result<()> {
    itinavis_viewer_sdk::run(preview)
}

fn preview(bytes: &[u8], truncated: bool) -> io::Result<(String, String)> {
    let rows = sample::parse(bytes, truncated)?;
    let settings = itinavis_plugin_sdk::settings()?;
    let width = match settings["cell_width"].as_str() {
        Some("16") => 16,
        Some("24") => 24,
        _ => 32,
    };
    Ok((
        rows.format.to_owned(),
        render::table(&rows, truncated, width),
    ))
}
