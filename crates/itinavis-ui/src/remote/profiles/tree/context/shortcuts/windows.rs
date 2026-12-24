use super::{Link, Path, Shortcut, io};
use ::windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile,
        },
        UI::Shell::{IShellLinkW, ShellLink as LinkClass},
    },
    core::{HSTRING, Interface},
};

pub(super) struct ShellLink;

fn with_link(f: impl FnOnce(IShellLinkW) -> windows_core::Result<()>) -> io::Result<()> {
    // All COM references are released on the creating thread before
    // uninitializing. A worker may already have joined another apartment.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if init.is_err() && init != RPC_E_CHANGED_MODE {
            return Err(io::Error::other(windows_core::Error::from_hresult(init)));
        }
        let result = CoCreateInstance(&LinkClass, None, CLSCTX_INPROC_SERVER).and_then(f);
        if init.is_ok() {
            CoUninitialize();
        }
        result.map_err(io::Error::other)
    }
}

impl Shortcut for ShellLink {
    const EXTENSION: Option<&'static str> = Some(".lnk");
    fn write(path: &Path, link: &Link) -> io::Result<()> {
        let mut args = String::new();
        if let Some(workspace) = &link.workspace {
            let value = workspace
                .to_str()
                .filter(|s| !s.contains('"'))
                .ok_or(io::ErrorKind::InvalidInput)?;
            // Double trailing separators before a closing quote (drive roots).
            let tail = value.len() - value.trim_end_matches('\\').len();
            args = format!("--workspace \"{value}{}\" ", "\\".repeat(tail));
        }
        args.push_str(&format!("--server {}", link.id));
        with_link(|shortcut| unsafe {
            shortcut.SetPath(&HSTRING::from(link.exe.as_os_str()))?;
            shortcut.SetArguments(&HSTRING::from(args))?;
            shortcut
                .cast::<IPersistFile>()?
                .Save(&HSTRING::from(path.as_os_str()), true)
        })
    }
}

#[test]
fn shell_reads_the_workspace_and_profile_id_back_from_the_link() {
    use ::windows::Win32::System::Com::STGM_READ;
    let dir = tempfile::tempdir().unwrap();
    let item = Link {
        exe: std::env::current_exe().unwrap(),
        workspace: Some(r"C:\Team files\Тест".into()),
        id: 99,
        name: "Build".into(),
    };
    let path = item.create(dir.path()).unwrap();
    let mut args = [0u16; 512];
    with_link(|shortcut| unsafe {
        shortcut
            .cast::<IPersistFile>()?
            .Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
        shortcut.GetArguments(&mut args)
    })
    .unwrap();
    assert_eq!(
        String::from_utf16_lossy(&args).trim_end_matches('\0'),
        r#"--workspace "C:\Team files\Тест" --server 99"#
    );
}
