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
    if source.len() > MAX_SOURCE || truncated {
        return Err("limit".into());
    }
    let extension = extension.to_ascii_lowercase();
    let extension = match extension.as_str() {
        "mjs" | "cjs" | "jsx" | "css" => extension.as_str(),
        _ => "js",
    };
    let formatted = invoke(source, extension).and_then(|out| out.formatted.ok_or("invalid".into()));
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
