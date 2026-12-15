//! A document lister can be disabled independently of raster image support.
use crate::raster::{self, Pixels};
use itinavis_plugins::Plugin;
use std::io;

pub fn supports(bytes: &[u8]) -> bool {
    raster::probe(Plugin::Pdf, bytes)
}

/// Render a zero-based PDF page on a worker thread and report the page count.
pub fn render(bytes: &[u8], page_index: u32) -> io::Result<(Pixels, u32)> {
    raster::render(Plugin::Pdf, bytes, page_index)
}
