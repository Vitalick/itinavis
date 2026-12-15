//! Preview an outline of Markdown ATX headings with source line numbers.

use std::{fmt::Write as _, io};

fn main() -> io::Result<()> {
    itinavis_viewer_sdk::run(outline)
}

fn outline(bytes: &[u8], truncated: bool) -> io::Result<(String, String)> {
    let settings = itinavis_plugin_sdk::settings()?;
    let numbers = settings["line_numbers"].as_bool().unwrap_or(true);
    render(bytes, truncated, numbers)
}

fn render(bytes: &[u8], truncated: bool, numbers: bool) -> io::Result<(String, String)> {
    // The last line can be missing part of the title or even part of a character.
    let bytes = if truncated {
        let end = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        &bytes[..end]
    } else {
        bytes
    };
    let text = str::from_utf8(bytes).map_err(io::Error::other)?;
    let mut body = String::new();
    let mut fence = None;
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let content = line.trim_start_matches(' ');
        if line.len() - content.len() > 3 {
            continue;
        }
        let Some(marker @ ('#' | '`' | '~')) = content.chars().next() else {
            continue;
        };
        let rest = content.trim_start_matches(marker);
        let width = content.len() - rest.len();
        if let Some((kind, minimum)) = fence {
            if marker == kind && width >= minimum && rest.trim_matches([' ', '\t']).is_empty() {
                fence = None;
            }
            continue;
        }
        if marker != '#' {
            if width >= 3 && (marker == '~' || !rest.contains('`')) {
                fence = Some((marker, width));
            }
            continue;
        }
        if width > 6 || !rest.starts_with([' ', '\t']) {
            continue;
        }
        let title = title(rest);
        if !title.is_empty() {
            let indent = (width - 1) * 2;
            if numbers {
                writeln!(body, "{:indent$}{}. {title}", "", index + 1)
                    .expect("writing to a String cannot fail");
            } else {
                writeln!(body, "{:indent$}{title}", "").expect("writing to a String cannot fail");
            }
        }
    }
    if body.is_empty() {
        body = if truncated {
            format!(
                "No headings in the first {} KiB",
                itinavis_viewer_sdk::LIMIT / 1024
            )
        } else {
            "No headings found".into()
        };
    }
    Ok(("Markdown outline".into(), body))
}

fn title(rest: &str) -> &str {
    let rest = rest.trim_end_matches([' ', '\t']);
    let stripped = rest.trim_end_matches('#');
    // Closing hashes require whitespace, so a title ending in C# stays intact.
    let text = if stripped.ends_with([' ', '\t']) {
        stripped
    } else {
        rest
    };
    text.trim_matches([' ', '\t'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_numbers_and_indentation_follow_the_source() {
        let text = "\u{feff}# Введение ###  \r\n\r\n   ##\tC#\r\n###### Deep\n# End";
        let (label, body) = outline(text.as_bytes(), false).unwrap();
        assert_eq!(label, "Markdown outline");
        assert_eq!(body, "1. Введение\n  3. C#\n          4. Deep\n5. End\n");
        assert_eq!(
            render(b"# Top\n## Sub", false, false).unwrap().1,
            "Top\n  Sub\n"
        );
    }

    #[test]
    fn excludes_fenced_and_indented_code_and_non_headings() {
        let text = concat!(
            "````md\n# code\n```\n# still code\n````\n",
            "~~~\n# code\n~~~ trailing\n# code\n~~~~\n",
            "    # indented\n\t# tab\n#tag\n####### too deep\n## ###\n# Title\n"
        );
        assert_eq!(outline(text.as_bytes(), false).unwrap().1, "16. Title\n");
    }

    #[test]
    fn truncated_input_can_end_mid_title_or_mid_character() {
        let text = "# A\n# Б";
        let bytes = &text.as_bytes()[..text.len() - 1];
        assert_eq!(outline(bytes, true).unwrap().1, "1. A\n");
        assert!(outline(bytes, false).is_err());
        assert_eq!(
            outline(b"# partial", true).unwrap().1,
            "No headings in the first 16 KiB"
        );
        assert_eq!(outline(b"no title", false).unwrap().1, "No headings found");
    }
}
