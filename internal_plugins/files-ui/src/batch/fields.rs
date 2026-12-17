//! Resolve only the metadata selected in the masks, on a background worker.
use super::rename::Masks;
use crate::{columns::content as wdx, label, search::plugins::fields as builtin};
use itinavis_files::{Entry, Kind};
use std::{collections::HashMap, io};

fn builtins(local: bool) -> impl Iterator<Item = (&'static str, &'static str)> {
    // The paired-extension search predicate needs a second operand.
    builtin::available(local).filter(|(key, _)| *key != "paired_extension")
}

fn prefix(id: &str) -> String {
    format!("wdx.{}.", id.strip_prefix("wdx-").unwrap_or(id))
}

pub(super) fn available(local: bool) -> Vec<(String, String)> {
    let mut fields: Vec<_> = builtins(local)
        .map(|(key, title)| (key.to_owned(), label(title)))
        .collect();
    if local {
        for addon in wdx::providers() {
            let Ok(names) = wdx::field_names(addon) else {
                continue;
            };
            let prefix = prefix(&addon.id);
            for name in names {
                if name.trim() == name && !name.contains(['[', ']', ':']) {
                    fields.push((
                        format!("{prefix}{name}"),
                        format!("{} · {name}", addon.title),
                    ));
                }
            }
        }
    }
    fields
}

pub(super) fn values(
    local: bool,
    entries: &[Entry],
    masks: &Masks,
) -> io::Result<Vec<HashMap<String, String>>> {
    let mut rows = vec![HashMap::new(); entries.len()];
    // Leave malformed masks to transform(), which reports the localized mask error.
    let Ok(keys) = masks.fields() else {
        return Ok(rows);
    };
    for (key, _) in builtins(local).filter(|(key, _)| keys.contains(key)) {
        for (entry, row) in entries.iter().zip(&mut rows) {
            if let Some(mut value) = builtin::value(entry, key).filter(|v| !v.is_empty()) {
                if key.ends_with("_time") {
                    value = value.replace(':', "-");
                }
                row.insert(key.to_owned(), value);
            }
        }
    }
    if !local || !keys.iter().any(|key| key.starts_with("wdx.")) {
        return Ok(rows);
    }
    for addon in wdx::providers() {
        let prefix = prefix(&addon.id);
        let requested: Vec<_> = keys
            .iter()
            .filter_map(|k| k.strip_prefix(&prefix))
            .collect();
        if requested.is_empty() {
            continue;
        }
        let mut files = entries.iter().zip(&mut rows).filter(|(entry, _)| {
            entry.kind == Kind::File
                && entry.path.is_absolute()
                && entry.path.to_str().is_some()
                && addon.matches_path(&entry.path)
        });
        loop {
            let mut batch: Vec<_> = files.by_ref().take(wdx::BATCH).collect();
            if batch.is_empty() {
                break;
            }
            let paths: Vec<_> = batch.iter().map(|(entry, _)| &entry.path).collect();
            for fields in requested.chunks(wdx::MAX_COLUMNS) {
                let values = wdx::read_fields(addon, fields, &paths)?;
                for ((_, row), values) in batch.iter_mut().zip(values) {
                    for (field, value) in fields.iter().zip(values) {
                        if let Some(value) = value.filter(|v| !v.is_empty()) {
                            row.insert(format!("{prefix}{field}"), value);
                        }
                    }
                }
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_masks_use_only_requested_listing_fields_in_input_order() {
        let entries = [
            Entry::posix("folder/ёжик.txt".into(), Kind::File, Some(0)),
            Entry::posix("folder/test".into(), Kind::File, None),
        ];
        let masks = Masks {
            name: "[=name:1-2]-[=size]-[=name:-1]".into(),
            extension: "[=extension]".into(),
            ..Masks::default()
        };
        let rows = values(false, &entries, &masks).unwrap();
        assert_eq!(rows[0].len(), 3);
        assert_eq!(rows[1], HashMap::from([("name".into(), "test".into())]));
        let run = |i: usize| {
            masks.transform(
                &entries[i],
                i,
                |s| Ok(s.into()),
                |key| rows[i].get(key).cloned(),
            )
        };
        assert_eq!(run(0).as_deref(), Ok("ёж-0-к.txt"));
        assert_eq!(run(1), Err("batch.error.no_value"));
    }

    #[test]
    fn remote_presets_cannot_request_local_plugins_or_properties() {
        let fields = available(false);
        assert!(fields.iter().any(|(key, _)| key == "size"));
        assert!(
            !fields
                .iter()
                .any(|(key, _)| key == "created" || key.starts_with("wdx."))
        );
        let entry = Entry::posix(std::env::current_exe().unwrap(), Kind::File, Some(1));
        let masks = Masks {
            name: "[=created][=accessed][=wdx.demo.Title][[]=size[]]".into(),
            ..Masks::default()
        };
        assert!(values(false, &[entry], &masks).unwrap()[0].is_empty());
    }
}
