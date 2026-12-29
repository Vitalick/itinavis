//! Desktop links carry only a workspace path and an opaque saved profile id.
use super::{Manager, Target};
use gpui_kit::{AppContext, Context, Window};
use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::ShellLink as Platform;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::DesktopEntry as Platform;
#[cfg(not(any(windows, target_os = "linux")))]
mod unsupported;
#[cfg(not(any(windows, target_os = "linux")))]
use unsupported::Unsupported as Platform;

trait Shortcut {
    const EXTENSION: Option<&'static str>;
    fn write(target: &Path, link: &Link) -> io::Result<()>;
}

#[cfg_attr(
    not(any(windows, target_os = "linux")),
    expect(
        dead_code,
        reason = "Only desktop shortcut writers read the launch arguments"
    )
)]
struct Link {
    exe: PathBuf,
    workspace: Option<PathBuf>,
    id: u64,
    name: String,
}

fn desktop() -> Option<PathBuf> {
    Platform::EXTENSION?;
    dirs::desktop_dir().filter(|dir| dir.is_dir())
}

impl Link {
    fn create(&self, dir: &Path) -> io::Result<PathBuf> {
        let ext = Platform::EXTENSION.ok_or(io::ErrorKind::Unsupported)?;
        let name = self
            .name
            .chars()
            .take(56)
            .map(|c| {
                if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect::<String>();
        let tmp = tempfile::Builder::new()
            .suffix(ext)
            .tempfile_in(dir)?
            .into_temp_path();
        Platform::write(&tmp, self)?;
        let mut tmp = tmp;
        for i in 1..=9999 {
            let suffix = if i == 1 {
                String::new()
            } else {
                format!(" ({i})")
            };
            let path = dir.join(format!("Itinavis - {name}{suffix}{ext}"));
            match tmp.persist_noclobber(&path) {
                Ok(()) => return Ok(path),
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => tmp = e.path,
                Err(e) => return Err(e.error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

impl Manager {
    pub(in crate::remote::profiles) fn desktop_shortcuts_supported() -> bool {
        desktop().is_some()
    }

    pub(super) fn create_shortcuts(
        &mut self,
        target: &Target,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self
            .action_profiles(target, self.store.read(cx))
            .into_iter()
            .filter(|p| !p.unavailable())
            .map(|p| (p.id, p.name.clone()))
            .collect::<Vec<_>>();
        let job = cx.background_spawn(async move {
            let dir = desktop().ok_or(io::ErrorKind::NotFound)?;
            let exe = itinavis_config::installation_exe()?;
            for (id, name) in selected {
                Link {
                    exe: exe.clone(),
                    workspace: itinavis_config::workspace().map(Path::to_owned),
                    id,
                    name,
                }
                .create(&dir)?;
            }
            io::Result::Ok(())
        });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |m, cx| {
                m.error = result.err().map(|_| "server.actions.shortcut_error");
                cx.notify();
            });
        })
        .detach();
    }
}

#[test]
fn shortcuts_never_replace_an_existing_link_or_leave_the_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let item = Link {
        exe: std::env::current_exe().unwrap(),
        workspace: Some(dir.path().join("team files")),
        id: 42,
        name: "build/../../Тест".to_string(),
    };
    if Platform::EXTENSION.is_none() {
        assert_eq!(
            item.create(dir.path()).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        return;
    }
    let first = item.create(dir.path()).unwrap();
    let body = std::fs::read(&first).unwrap();
    assert!(!body.is_empty());
    let second = item.create(dir.path()).unwrap();
    assert_eq!(first.parent(), Some(dir.path()));
    assert_eq!(second.parent(), Some(dir.path()));
    assert_ne!(first, second);
    assert_eq!(body, std::fs::read(&first).unwrap());
}
