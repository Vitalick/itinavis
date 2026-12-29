//! An elevated desktop is a normal instance of Itinavis. Windows grants
//! elevation to the process at launch and the token lives until process exit.
use super::*;
use serde::{Deserialize, Serialize};
use std::io;

#[cfg(all(test, windows))]
mod tests;
#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
use unsupported::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;
#[cfg(windows)]
pub(crate) use windows::{elevated_process, run_installer};

trait Elevation {
    type Receipt;
    const SUPPORTED: bool;
    fn elevated() -> bool;
    fn incoming() -> io::Result<Option<(Desktop, Self::Receipt)>>;
    fn ready(receipt: Self::Receipt) -> io::Result<()>;
    fn relaunch(
        win: &Window,
        desktop: Desktop,
    ) -> impl Future<Output = io::Result<()>> + Send + 'static;
    fn cancelled(error: &io::Error) -> bool;
}

pub(super) fn active() -> bool {
    Native::elevated()
}

pub(super) fn can_request() -> bool {
    Native::SUPPORTED && !active()
}

#[::core::prelude::v1::test]
fn elevation_status_matches_title_and_request_availability() {
    assert_eq!(window_title().contains("Administrator"), active());
    assert_eq!(can_request(), Native::SUPPORTED && !active());
}

pub(super) fn window_title() -> &'static str {
    if active() {
        "Itinavis · Administrator"
    } else {
        "Itinavis"
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) enum Target {
    Folder(PathBuf),
    View(PathBuf),
    Edit(PathBuf),
}

impl Target {
    fn path(&self) -> &std::path::Path {
        match self {
            Self::Folder(p) | Self::View(p) | Self::Edit(p) => p,
        }
    }

    fn folder(&self) -> Option<&std::path::Path> {
        match self {
            Self::Folder(p) => Some(p),
            Self::View(p) | Self::Edit(p) => p.parent(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Desktop {
    workspace: Option<PathBuf>,
    layout: tabs::SavedLayout,
    target: Target,
}

pub(super) struct Acknowledge(<Native as Elevation>::Receipt);

impl Acknowledge {
    pub(super) fn ready(self) -> io::Result<()> {
        Native::ready(self.0)
    }
}

pub(super) struct Restart(Desktop, Acknowledge);

pub(super) fn incoming() -> io::Result<Option<Restart>> {
    Ok(Native::incoming()?.map(|(data, receipt)| Restart(data, Acknowledge(receipt))))
}

impl Restart {
    pub(super) fn configure(&self) -> io::Result<PathBuf> {
        let data = &self.0;
        let path = data
            .layout
            .restart_folder()
            .filter(|p| Some(*p) == data.target.folder())
            .ok_or(io::ErrorKind::InvalidData)?;
        if let Some(root) = &data.workspace {
            if !root.is_absolute() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            itinavis_config::set_workspace(root.clone())?;
        }
        Ok(path.to_owned())
    }

    pub(super) fn bounds(&self, cx: &App) -> Option<(WindowBounds, Option<DisplayId>)> {
        self.0.layout.restart_bounds(cx)
    }

    pub(super) fn open(
        self,
        folder: Location,
        win: &mut Window,
        cx: &mut App,
    ) -> (Entity<Workspace>, Option<Acknowledge>) {
        let w = cx.new(|cx| {
            let mut w = Workspace::init_workspace(folder, true, true, win, cx);
            w.secondary_window = false;
            w.restored = true;
            if itinavis_plugins::enabled(itinavis_plugins::Plugin::Transfers) {
                w.load_recovery(cx);
            }
            // Never run a startup command, open a connection, or reuse sudo
            // merely because the desktop was restored across an elevation.
            w.restore_desktop(self.0.layout, true, win, cx);
            if !matches!(self.0.target, Target::Folder(_)) {
                w.after_restart = Some(self.0.target);
            }
            w
        });
        (w, Some(self.1))
    }
}

#[derive(Default)]
struct Restarting(bool);
impl Global for Restarting {}

impl Workspace {
    pub(super) fn resume_admin_open(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.after_restart.is_none()
            || self.files.is_empty()
            || self.active_pane(cx).listing_status() == itinavis_files_ui::ListingStatus::Pending
        {
            return false;
        }
        let Some(target) = self.after_restart.take() else {
            return false;
        };
        // Selection is stored by name, never retry against a nearby row if
        // the user moved the cursor or the file disappeared during the prompt.
        if self.active_pane(cx).selected_file_path() != Some(target.path()) {
            self.notice = Some(format!(
                "{} · {}",
                label("editor.versions.error"),
                target.path().display()
            ));
            cx.notify();
            return false;
        }
        match target {
            Target::View(_) => self.show_preview(None, cx),
            Target::Edit(_) => self.edit_document(false, win, cx),
            Target::Folder(_) => return false,
        }
        true
    }

    pub(super) fn preview_denied(&self, path: PathBuf, cx: &mut Context<Self>) {
        let handle = self.handle;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    if w.preview
                        .as_ref()
                        .is_some_and(|p| !p.editing && p.source == w.active)
                        && w.active_pane(cx).selected_file_path() == Some(&path)
                    {
                        w.offer_admin(Target::View(path), win, cx);
                    }
                });
            });
        });
    }

    fn restart_blocker(&self, cx: &App) -> Option<&'static str> {
        if self
            .editor
            .as_ref()
            .is_some_and(|ed| !ed.read(cx).dirty_names(cx).is_empty())
        {
            return Some("admin.unsaved");
        }
        if self.files.keys().any(|id| self.locked(*id, cx)) {
            return Some("terminal.lock.locked");
        }
        if self.transfers.busy()
            || self.connecting
            || self.editor.as_ref().is_some_and(|ed| ed.read(cx).busy)
            || self
                .files
                .values()
                .any(|slot| slot.pane.read(cx).renaming(cx))
        {
            return Some("admin.busy");
        }
        None
    }

    fn desktop_blocker(&self, cx: &Context<Self>) -> Option<&'static str> {
        self.restart_blocker(cx).or_else(|| {
            Self::other_workspaces(cx)
                .iter()
                .find_map(|other| other.read(cx).restart_blocker(cx))
        })
    }

    pub(super) fn offer_admin(&mut self, target: Target, win: &mut Window, cx: &mut Context<Self>) {
        if !can_request() || cx.default_global::<Restarting>().0 || win.has_active_dialog(cx) {
            return;
        }
        if let Some(key) = self.desktop_blocker(cx) {
            self.notice = Some(label(key));
            cx.notify();
            return;
        }
        let owner = cx.weak_entity();
        let id = self.active;
        win.open_alert_dialog(cx, move |dialog, win, _| {
            let owner = owner.clone();
            let target = target.clone();
            dialog
                .confirm()
                .title(label("admin.request"))
                .width((win.rem_size() * 35.).min(win.viewport_size().width - px(32.)))
                .child(div().truncate().child(target.path().display().to_string()))
                .child(label("admin.detail"))
                .footer(commands::buttons("admin.restart"))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        if id == w.active {
                            w.restart_admin(target.clone(), win, cx);
                        }
                    });
                    true
                })
        });
    }

    fn restart_admin(&mut self, target: Target, win: &mut Window, cx: &mut Context<Self>) {
        if !can_request() || cx.default_global::<Restarting>().0 {
            return;
        }
        if let Some(key) = self.desktop_blocker(cx) {
            self.notice = Some(label(key));
            cx.notify();
            return;
        }
        let Some(layout) = target
            .folder()
            .and_then(|path| self.restart_snapshot(path, cx))
        else {
            self.notice = Some(label("admin.failed"));
            cx.notify();
            return;
        };
        let desktop = Desktop {
            workspace: itinavis_config::workspace().map(ToOwned::to_owned),
            layout,
            target,
        };
        cx.default_global::<Restarting>().0 = true;
        self.notice = Some(label("admin.wait"));
        cx.notify();
        let work = cx.background_spawn(Native::relaunch(win, desktop));
        cx.spawn(async move |owner, cx| {
            let result = work.await;
            // Do not close the old desktop if the prompt was cancelled, if
            // startup failed, or if work began in another window meanwhile.
            cx.update(|cx| {
                cx.default_global::<Restarting>().0 = false;
                if result.is_ok()
                    && Self::workspaces(cx).all(|w| w.read(cx).restart_blocker(cx).is_none())
                {
                    cx.quit();
                    return;
                }
                let _ = owner.update(cx, |w, cx| {
                    w.notice = match result {
                        Err(e) if Native::cancelled(&e) => Some(label("admin.cancelled")),
                        Err(e) => Some(format!("{} · {e}", label("admin.failed"))),
                        Ok(_) => Some(label("admin.preserved")),
                    };
                    cx.notify();
                });
            });
        })
        .detach();
    }
}
