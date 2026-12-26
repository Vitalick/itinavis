//! Styled text is an additional pasteboard flavor. The plain selection is
//! always authoritative, including block padding and soft wraps.
use super::{Appearance, Palette, Selection};
use std::fmt::Write;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod unsupported;
#[cfg(target_os = "macos")]
use macos::Platform;
#[cfg(not(target_os = "macos"))]
use unsupported::Platform;

trait StyledClipboard {
    const AVAILABLE: bool;
    const COPY_SHORTCUT: &'static str;
    const PASTE_SHORTCUT: &'static str;
    fn write(text: &str, html: &str) -> bool;
}

pub(super) const COPY_SHORTCUT: &str = Platform::COPY_SHORTCUT;
pub(super) const PASTE_SHORTCUT: &str = Platform::PASTE_SHORTCUT;

pub(super) fn supported() -> bool {
    Platform::AVAILABLE
}
pub(super) fn copy(text: &str, html: &str) -> bool {
    Platform::write(text, html)
}

pub(super) fn html(
    text: &str,
    screen: &vt100::Screen,
    selected: Option<Selection>,
    palette: &Palette,
    appearance: &Appearance,
) -> String {
    let family = appearance
        .family
        .as_deref()
        .unwrap_or(super::FONT)
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect::<String>();
    let plain = palette.plain();
    let mut html = format!(
        "<meta charset=\"utf-8\"><pre style=\"font-family:'{family}',monospace;font-size:{}px;background-color:#{:06x};color:#{:06x}\">",
        appearance.size.pixels(),
        plain.background(),
        plain.foreground()
    );
    let mut rest = text;
    let (rows, cols) = screen.size();
    let mut previous = None;
    'grid: for row in 0..rows {
        for col in 0..cols {
            if rest.is_empty() {
                break 'grid;
            }
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation()
                || selected.is_some_and(|s| {
                    !(s.contains(row, col) || cell.is_wide() && s.contains(row, col + 1))
                })
            {
                continue;
            }
            while let Some(tail) = rest.strip_prefix('\n') {
                html.push('\n');
                rest = tail;
            }
            let part = if cell.has_contents() {
                cell.contents()
            } else {
                " "
            };
            let Some(tail) = rest.strip_prefix(part) else {
                continue;
            };
            rest = tail;
            let style = palette.style(cell, false);
            if previous != Some(style) {
                if previous.is_some() {
                    html.push_str("</span>");
                }
                previous = Some(style);
                let face = appearance.face;
                let _ = write!(
                    html,
                    "<span style=\"color:#{:06x};background-color:#{:06x};font-weight:{};font-style:{};text-decoration:{}{}\">",
                    style.foreground(),
                    style.background(),
                    if style.is_bold() { 700 } else { face.weight },
                    if style.is_italic() || face.italic {
                        "italic"
                    } else {
                        "normal"
                    },
                    if style.is_underlined() || face.underline {
                        "underline "
                    } else {
                        ""
                    },
                    if face.strike { "line-through" } else { "" }
                );
            }
            escape(&mut html, part);
        }
    }
    if previous.is_some() {
        html.push_str("</span>");
    }
    escape(&mut html, rest);
    html.push_str("</pre>");
    html
}

fn escape(to: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '<' => to.push_str("&lt;"),
            '>' => to.push_str("&gt;"),
            '&' => to.push_str("&amp;"),
            _ => to.push(ch),
        }
    }
}

#[test]
fn styled_selection_escapes_output_and_omits_unselected_text() {
    let mut parser = vt100::Parser::new(1, 30, 0);
    parser.process(b"skip\x1b[31;1m<&>\x1b[mend");
    let selection = Selection::new((0, 4), (0, 6), false);
    let palette = itinavis_terminal::Scheme::Dark.palette(0, 0, true);
    let body = html(
        &selection.text(parser.screen()),
        parser.screen(),
        Some(selection),
        &palette,
        &Appearance::default(),
    );
    assert!(body.contains("&lt;&amp;&gt;") && body.contains("font-weight:700"));
    assert!(!body.contains("skip") && !body.contains("end"));
}
