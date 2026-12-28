//! Profile import is previewed from a read-only input. Only the settings file is published.
use super::*;
use itinavis_plugins::ini as itinavis_import;
use serde::{Deserialize, Serialize};
use settings::config_file;
use std::io;
mod paths;
mod plan;
mod reader;
mod tabs;
#[cfg(test)]
mod tests;
mod wizard;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    pub tabs: [Vec<itinavis_import::Tab>; 2],
    pub restore: Option<bool>,
}

fn current() -> io::Result<Option<Vec<u8>>> {
    match itinavis_config::read_config(config_file("appearance")?) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn backup_file(slot: bool) -> io::Result<PathBuf> {
    config_file(if slot {
        "before-import-1.json"
    } else {
        "before-import-0.json"
    })
}
fn unchanged(base: &Settings, original: &Option<Vec<u8>>) -> io::Result<()> {
    if let Some(error) = &base.read_error {
        return Err(io::Error::other(error.clone()));
    }
    if &current()? != original {
        return Err(io::Error::other(label("import.stale")));
    }
    Ok(())
}
// Use the other backup slot so a failed publication leaves even the preceding undo intact.
fn publish(
    base: &Settings,
    original: &Option<Vec<u8>>,
    mut draft: Settings,
) -> io::Result<Option<Settings>> {
    unchanged(base, original)?;
    if serde_json::to_value(base)? == serde_json::to_value(&draft)? {
        return Ok(None);
    }
    let slot = !base.imported.restore.unwrap_or(true);
    let mut before = base.clone();
    before.imported.restore = None;
    before.bars.commands.clear();
    settings::write_json(&backup_file(slot)?, &before)?;
    unchanged(base, original)?;
    draft.imported.restore = Some(slot);
    draft.save()?;
    Ok(Some(draft))
}
fn restore(base: &Settings, original: &Option<Vec<u8>>) -> io::Result<Settings> {
    unchanged(base, original)?;
    let slot = base.imported.restore.ok_or(io::ErrorKind::NotFound)?;
    let before: Settings =
        serde_json::from_slice(&itinavis_config::read_config(backup_file(slot)?)?)?;
    let mut next = base.clone();
    next.restore_import_fields(before);
    next.imported.restore = None;
    next.save()?;
    Ok(next)
}
impl Workspace {
    fn install_import(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.publish_settings(settings, cx);
        cx.refresh_windows();
        cx.notify();
    }
    pub(super) fn undo_import_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let original = match current() {
            Ok(bytes) => bytes,
            Err(e) => {
                self.settings_error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let original = original.clone();
            let owner = owner.clone();
            d.confirm()
                .title(label("import.undo"))
                .description(label("import.undo_help"))
                .footer(commands::buttons("import.undo"))
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |w, cx| match restore(&w.settings, &original) {
                        Ok(next) => w.install_import(next, cx),
                        Err(e) => {
                            w.settings_error = Some(e.to_string());
                            cx.notify();
                        }
                    });
                    true
                })
        });
    }
}
