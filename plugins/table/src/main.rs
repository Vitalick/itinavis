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
    Ok((rows.format.to_owned(), render::table(&rows, truncated)))
}
