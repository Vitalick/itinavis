use super::*;

fn create_links(paths: Vec<PathBuf>, folder: &Path) -> io::Result<()> {
    for source in paths {
        let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        for index in 0..=999 {
            let mut candidate = name.to_owned();
            if index > 0 {
                candidate.push(format!(" ({index})"));
            }
            match Workspace::create_link(&source, &folder.join(candidate)) {
                Ok(()) => break,
                Err(error) if index < 999 && error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

impl Workspace {
    pub(crate) fn confirm_file_links(
        &self,
        files: &DraggedFiles,
        target: Location,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths: Vec<_> = files.entries.iter().map(|e| e.path.clone()).collect();
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, paths, target) = (owner.clone(), paths.clone(), target.clone());
            dialog
                .confirm()
                .title(label("transfer.link"))
                .child(label("transfer.link_confirm"))
                .child(target.path.display().to_string())
                .footer(crate::commands::buttons("transfer.link"))
                .on_ok(move |_, _, cx| {
                    let paths = paths.clone();
                    let target = target.clone();
                    let dir = target.path.clone();
                    let _ = owner.update(cx, |_, cx| {
                        let job = cx.background_spawn(async move { create_links(paths, &dir) });
                        cx.spawn(async move |owner, cx| {
                            let result = job.await;
                            let _ = owner.update(cx, |w, cx| {
                                w.refresh_location(&target, cx);
                                if let Err(error) = result {
                                    w.notice =
                                        Some(format!("{}: {error}", label("transfer.link_error")));
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    });
                    true
                })
        });
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn file_drag_links_preserve_sources_and_do_not_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("links");
    std::fs::create_dir(&dest).unwrap();
    let source = dir.path().join("Пример.txt");
    std::fs::write(&source, b"source").unwrap();
    create_links(vec![source.clone(), source.clone()], &dest).unwrap();
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 2);
    assert_eq!(std::fs::read(&source).unwrap(), b"source");
}
