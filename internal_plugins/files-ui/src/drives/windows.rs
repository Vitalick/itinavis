use super::*;

impl DriveDesktop for FilePane {
    const TRASH_TITLE: &'static str = "drives.recycle_bin";
    const SELECTOR_WIDTH: f32 = 5.;
    const SPECIAL_MENUS: bool = true;
    const HAS_DRIVE_FALLBACK: bool = true;
    const PINNED_FOLDERS: Option<fn() -> Vec<PathBuf>> = Some(pinned::load);

    fn probe_volume(drive: &mut Drive) -> computer::Volume {
        shell::probe(drive)
    }

    fn is_share(root: &Path) -> bool {
        use std::path::{Component, Prefix};
        matches!(root.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
    }

    /// Only fall back when the drive itself cannot be listed. A missing or
    /// protected child must leave the previous folder and its cursor alone.
    fn available_drive(path: &Path) -> Option<(PathBuf, Vec<Entry>)> {
        use itinavis_files::{FileSource, LocalFiles, drives};
        use std::path::{Component, Prefix};
        let Component::Prefix(prefix) = path.components().next()? else {
            return None;
        };
        let (Prefix::Disk(disk) | Prefix::VerbatimDisk(disk)) = prefix.kind() else {
            return None;
        };
        let root = path.ancestors().last()?;
        if !path.is_absolute() || std::fs::read_dir(root).is_ok() {
            return None;
        }
        drives::list().ok()?.into_iter().find_map(|drive| {
            let Component::Prefix(p) = drive.root.components().next()? else {
                return None;
            };
            if matches!(p.kind(),Prefix::Disk(other) if other.eq_ignore_ascii_case(&disk)) {
                return None;
            }
            LocalFiles
                .list(&drive.root)
                .ok()
                .map(|entries| (drive.root, entries))
        })
    }

    fn show_drive_context(
        &mut self,
        target: &DriveTarget,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((catalog, _)) = &self.drives.monitor else {
            return;
        };
        let Some(show) = context::windows::prepare_drive(target, win, cx.theme().is_dark()) else {
            let title = match target {
                DriveTarget::Volume(root) => root.display().to_string(),
                DriveTarget::Computer => label("drives.all"),
                DriveTarget::Trash => trash_title(),
            };
            self.error = Some(format!("{} · {title}", label("drives.menu_error")));
            cx.notify();
            return;
        };
        // Keep the picker and its focus alive underneath the Shell. Esc only
        // cancels the native menu. A command closes the originating picker.
        let picker = self.drives.picker_id();
        let catalog = catalog.downgrade();
        cx.spawn(async move |owner, cx| {
            if show.await {
                let _ = catalog.update(cx, |catalog, cx| catalog.refresh(true, cx));
                let _ = owner.update(cx, |pane, cx| {
                    pane.close_drive_picker(picker, cx);
                });
            }
        })
        .detach();
    }
}

#[::core::prelude::v1::test]
fn failed_child_does_not_change_drives() {
    let dir = tempfile::tempdir().unwrap();
    assert!(FilePane::available_drive(&dir.path().join("missing")).is_none());
    assert!(FilePane::available_drive(Path::new(r"\\server\share")).is_none());
}
