//! Host-side web document adapter. A map operation never requests a file by
//! name. The host supplies the bytes of an explicitly selected sibling.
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
    pub map_name: Option<String>,
}

// Only a final JS/CSS comment naming a plain sibling can override <file>.map.
// Never resolve URLs, paths, alternate streams, escapes or device names.
fn map_name(source: &str) -> Option<&str> {
    let (leading, name) = source.trim_end().rsplit_once("sourceMappingURL=")?;
    let leading = leading.trim_end();
    let name = if leading.ends_with("/*#") || leading.ends_with("/*@") {
        name.strip_suffix("*/")?.trim()
    } else if leading.ends_with("//#") || leading.ends_with("//@") {
        name.trim()
    } else {
        return None;
    };
    let name = name.strip_prefix("./").unwrap_or(name);
    if name.len() > 255
        || name.starts_with('.')
        || !name.ends_with(".map")
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return None;
    }
    let stem = name.split('.').next()?.to_ascii_uppercase();
    if matches!(stem.as_str(), "AUX" | "CON" | "PRN" | "NUL")
        || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().nth(3).is_some_and(char::is_numeric)
    {
        return None;
    }
    Some(name)
}

#[derive(Debug)]
pub struct Source {
    pub name: String,
    pub text: String,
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
            map_name: if truncated {
                None
            } else {
                map_name(source).map(str::to_owned)
            },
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

    #[test]
    fn only_a_plain_map_filename_from_the_final_comment_is_used() {
        assert_eq!(
            map_name("alert(1);\n//# sourceMappingURL=dist.12.map\n"),
            Some("dist.12.map")
        );
        assert_eq!(
            map_name("a{}/*# sourceMappingURL=./style.map */"),
            Some("style.map")
        );
        for invalid in [
            "../other.map",
            "sub/file.map",
            r"..\other.map",
            "https://host/x.map",
            "data:other.map",
            "CON.map",
            "%2f.map",
            "foo:bar.map",
            "secret.txt",
            ".hidden.map",
        ] {
            assert_eq!(map_name(&format!("//# sourceMappingURL={invalid}")), None);
        }
        assert!(map_name("sourceMappingURL=x.map").is_none());
    }
}
