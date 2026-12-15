include!("../register.rs");

#[path = "../../../sdk/native/document.rs"]
pub mod document;

use document::{
    Text,
    web::{Item, MAX_FILES, MAX_MAP, MAX_OUTPUT, MAX_SOURCE, Sink},
};
use serde::Deserialize;

type Result<T> = std::result::Result<T, &'static str>;

fn format(source: &str, extension: &str) -> Result<String> {
    let result = if extension == "css" {
        malva::format_text(source, malva::Syntax::Css, &Default::default())
            .map_err(|_| "invalid")?
    } else {
        let allocator = oxc_allocator::Allocator::default();
        let kind = match extension {
            "cjs" => oxc_span::SourceType::cjs(),
            "mjs" => oxc_span::SourceType::mjs(),
            "jsx" => oxc_span::SourceType::jsx(),
            _ => oxc_span::SourceType::unambiguous(),
        };
        let parsed = oxc_parser::Parser::new(&allocator, source, kind).parse();
        if parsed.fatal_error || !parsed.diagnostics.is_empty() {
            return Err("invalid");
        }
        oxc_codegen::Codegen::new().build(&parsed.program).code
    };
    if result.len() > MAX_OUTPUT {
        return Err("limit");
    }
    Ok(result)
}

#[derive(Deserialize)]
struct Map {
    version: u8,
    sources: Vec<Option<String>>,
    #[serde(rename = "sourcesContent", default)]
    content: Option<Vec<Option<String>>>,
}

fn sources(text: &str) -> Result<Vec<(String, String)>> {
    // Nothing here resolves a URL or reads a file. Ignore sourceRoot and
    // mappings: the viewer only needs the original embedded documents.
    let map: Map = serde_json::from_str(text).map_err(|_| "invalid")?;
    if map.version != 3 {
        return Err("invalid");
    }
    let Some(content) = map.content else {
        return Err("missing");
    };
    if map.sources.len() != content.len() {
        return Err("invalid");
    }
    if map.sources.len() > MAX_FILES {
        return Err("limit");
    }
    let mut files = Vec::new();
    for (index, (name, value)) in map.sources.into_iter().zip(content).enumerate() {
        if let Some(value) = value {
            let name = name
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("#{}", index + 1));
            if name.len() > document::MAX_PATH {
                return Err("limit");
            }
            files.push((name, value));
        }
    }
    if files.is_empty() {
        Err("missing")
    } else {
        Ok(files)
    }
}

/// # Safety
/// Both UTF-8 inputs live through this call. The sink is synchronous, does
/// not retain borrowed strings, and returns false to cancel the operation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_web_v1(
    source: Text<'_>,
    extension: Text<'_>,
    sink: Sink,
) -> bool {
    if sink.context.is_null() {
        return false;
    }
    // SAFETY: the caller lends these slices until the last callback.
    let Some(extension) = (unsafe { extension.read(1024) }) else {
        return false;
    };
    let limit = if extension == "map" {
        MAX_MAP
    } else {
        MAX_SOURCE
    };
    // SAFETY: the caller lends a valid slice, with an independent size bound.
    let Some(source) = (unsafe { source.read(limit) }) else {
        return false;
    };
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    std::panic::catch_unwind(|| {
        // SAFETY: the sink only borrows a string during its synchronous call.
        let send = |item: Item<'_>| unsafe { (sink.emit)(sink.context, item) };
        let result = if extension == "map" {
            sources(source).map(|files| {
                files.iter().all(|(name, body)| {
                    send(Item::Source(name.as_str().into(), body.as_str().into()))
                })
            })
        } else {
            format(source, extension).map(|text| send(Item::Formatted(text.as_str().into())))
        };
        result.unwrap_or_else(|reason| {
            send(Item::Error(reason.into()));
            false
        })
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javascript_and_css_are_parsed_not_split_at_punctuation() {
        let js = format(r#"function f(x){return /[;{}]/.test(x)?"a;b":"z";}"#, "js").unwrap();
        assert!(js.contains("/[;{}]/") && js.contains("a;b") && js.lines().count() > 1);
        let css = format(r#".a{content:"{;}";color:red}"#, "css").unwrap();
        assert!(css.contains("{;}") && css.contains("color: red") && css.lines().count() > 1);
        assert!(format("function (", "js").is_err());
    }

    #[test]
    fn maps_only_use_embedded_text_and_preserve_correspondence() {
        let json = r#"{"version":3,"sources":["unused","../a.ts"],"sourcesContent":[null,"let x: string;"]}"#;
        assert_eq!(
            sources(json).unwrap(),
            [("../a.ts".into(), "let x: string;".into())]
        );
        assert_eq!(
            sources(r#"{"version":3,"sources":["a.ts"]}"#).unwrap_err(),
            "missing"
        );
        assert_eq!(
            sources(r#"{"version":2,"sources":[]}"#).unwrap_err(),
            "invalid"
        );
    }
}
