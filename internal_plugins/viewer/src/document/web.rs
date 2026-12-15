//! Host-side web document adapter. A map operation never requests a file by
//! name. The host supplies the bytes of a single same-name sibling.
use super::{
    Document, Kind,
    wire::{MAX_PATH, Text, web::*},
};
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
};

#[derive(Debug)]
pub struct Web {
    pub language: &'static str,
    pub formatted: Result<String, String>,
}

#[derive(Debug)]
pub struct Source {
    pub name: String,
    pub text: String,
}

impl Source {
    /// Source-map names are labels, never paths to read. A bundler may use
    /// either kind of separator and append a query or a module fragment.
    pub fn file_name(&self) -> &str {
        self.name
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
    }
}

/// Only a unique full filename can identify the entry point of a bundle.
fn matching_source(asset: &str, files: &[Source]) -> Option<usize> {
    let mut matches = files
        .iter()
        .enumerate()
        .filter(|(_, file)| file.file_name() == asset);
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

/// One neighboring map produces one read-only view. Some bundles have no
/// namesake, so retain their embedded units in map order, with boundaries.
pub fn mapped_source(asset: &str, map: &str) -> Result<Source, String> {
    let mut files = sources(map)?;
    if files.is_empty() {
        return Err("missing".into());
    }
    if files.len() == 1 {
        return Ok(files.remove(0));
    }
    if let Some(index) = matching_source(asset, &files) {
        return Ok(files.swap_remove(index));
    }
    let mut text = String::new();
    for file in files {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        let name = file.name.replace(char::is_control, "").replace("*/", "* /");
        text.push_str("/* ");
        text.push_str(&name);
        text.push_str(" */\n");
        text.push_str(&file.text);
    }
    Ok(Source {
        name: asset.to_owned(),
        text,
    })
}

struct Output {
    formatted: Option<String>,
    files: Vec<Source>,
    error: Option<String>,
    map: bool,
    remaining: usize,
}

impl Output {
    fn copy(&mut self, field: Text<'_>, limit: usize) -> Option<String> {
        // SAFETY: fields are read inside their originating ABI callback.
        let text = unsafe { field.read(limit.min(self.remaining)) }?;
        self.remaining -= text.len();
        Some(text.to_owned())
    }

    fn accept(&mut self, item: Item<'_>) -> Option<()> {
        if self.error.is_some() {
            return None;
        }
        match item {
            Item::Formatted(text) if !self.map && self.formatted.is_none() => {
                self.formatted = Some(self.copy(text, MAX_OUTPUT)?);
            }
            Item::Source(name, source) if self.map && self.files.len() < MAX_FILES => {
                let name = self.copy(name, MAX_PATH)?;
                let text = self.copy(source, MAX_MAP)?;
                self.files.push(Source { name, text });
            }
            Item::Error(reason) => {
                self.error = Some(self.copy(reason, 128)?);
                return None;
            }
            _ => return None,
        }
        Some(())
    }
}

/// # Safety
/// The caller returns the original exclusive output context and valid strings.
unsafe extern "C" fn emit(context: *mut c_void, item: Item<'_>) -> bool {
    // SAFETY: only this callback accesses the output until it returns.
    let Some(output) = (unsafe { context.cast::<Output>().as_mut() }) else {
        return false;
    };
    if matches!(
        catch_unwind(AssertUnwindSafe(|| output.accept(item))),
        Ok(Some(()))
    ) {
        return true;
    }
    output.error.get_or_insert_with(|| "limit".into());
    false
}

fn invoke(source: &str, extension: &str) -> Result<Output, String> {
    let map = extension == "map";
    if source.len() > if map { MAX_MAP } else { MAX_SOURCE } {
        return Err("limit".into());
    }
    // SAFETY: the web v1 provider exports precisely this Parse signature.
    let parse = unsafe { itinavis_plugins::native_symbol::<Parse>(Kind::Web.plugin(), SYMBOL) }
        .ok_or("plugin_unavailable")?;
    let mut output = Output {
        formatted: None,
        files: Vec::new(),
        error: None,
        map,
        remaining: if map { MAX_MAP } else { MAX_OUTPUT },
    };
    let sink = Sink {
        context: std::ptr::from_mut(&mut output).cast(),
        emit,
    };
    // SAFETY: the borrowed input and output outlive this synchronous call.
    let ok = unsafe { parse(source.into(), extension.into(), sink) };
    if let Some(reason) = output.error {
        return Err(reason);
    }
    if !ok {
        return Err("invalid".into());
    }
    Ok(output)
}

pub fn sources(text: &str) -> Result<Vec<Source>, String> {
    invoke(text, "map").map(|out| out.files)
}

pub(super) fn read(source: &str, extension: &str, truncated: bool) -> Result<Document, String> {
    if source.len() > MAX_SOURCE {
        return Err("limit".into());
    }
    let extension = extension.to_ascii_lowercase();
    let extension = match extension.as_str() {
        "mjs" | "cjs" | "jsx" | "css" => extension.as_str(),
        _ => "js",
    };
    // Keep source-map access even when the generated file is only a prefix.
    // Passing a partial bundle to a formatter can produce misleading output.
    let formatted = if truncated {
        Err("incomplete".into())
    } else {
        invoke(source, extension).and_then(|out| out.formatted.ok_or("invalid".into()))
    };
    if matches!(&formatted, Err(e) if e == "plugin_unavailable") {
        return Err("plugin_unavailable".into());
    }
    // Invalid generated code may still have readable embedded sources.
    Ok(Document {
        title: Kind::Web.name().into(),
        web: Some(Web {
            language: if extension == "css" {
                "css"
            } else {
                "javascript"
            },
            formatted,
        }),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(asset: &str, names: &[&str]) -> Option<String> {
        let files: Vec<_> = names
            .iter()
            .map(|name| Source {
                name: name.to_string(),
                text: String::new(),
            })
            .collect();
        matching_source(asset, &files).map(|i| files[i].name.clone())
    }

    #[test]
    fn exact_name_outranks_other_bundle_members_in_either_order() {
        let exact = "webpack:///src/main.js?abc#part";
        let mut names = ["main.jsx", "main.ts", exact, "lib/main.js.old"];
        for _ in 0..2 {
            assert_eq!(pick("main.js", &names).as_deref(), Some(exact));
            names.reverse();
        }
        let css = r"..\styles\тема.min.css";
        assert_eq!(
            pick("тема.min.css", &["тема.ts", css]).as_deref(),
            Some(css)
        );
        assert!(pick("main.js", &["main.ts", "utils.js"]).is_none());
    }

    #[test]
    fn a_bundle_without_one_matching_unit_opens_as_one_ordered_document() {
        let map = r#"{"version":3,"sources":["index1.js","index2.js","*/index3.js"],"sourcesContent":["one","two","three"]}"#;
        let view = mapped_source("index.js", map).unwrap();
        assert_eq!(view.name, "index.js");
        assert_eq!(
            view.text,
            "/* index1.js */\none\n\n/* index2.js */\ntwo\n\n/* * /index3.js */\nthree"
        );
    }

    #[test]
    fn ambiguous_and_unrelated_names_never_select_a_random_file() {
        assert!(pick("one.js", &["a/one.js", "b/one.js", "one.ts"]).is_none());
        assert!(pick("one.js", &["one.ts", "one.tsx"]).is_none());
        assert!(pick("one.js", &["unrelated.ts"]).is_none());
        assert!(pick("one.js", &["One.js", "one.js.map", "one.css", "tone.js"]).is_none());
    }
}
