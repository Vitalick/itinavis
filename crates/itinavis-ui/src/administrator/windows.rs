//! Windows relaunch with the system consent dialog. The pipe transfers one
//! desktop snapshot and an acknowledgement, never a stream of commands.
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_ANONYMOUS,
        SECURITY_SQOS_PRESENT,
    },
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Pipes::*,
        Threading::{
            GetCurrentProcess, GetProcessId, OpenProcess, OpenProcessToken,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
    UI::{
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

pub(super) struct Native;

impl super::Elevation for Native {
    type Receipt = Acknowledge;
    const SUPPORTED: bool = true;

    fn elevated() -> bool {
        elevated()
    }

    fn incoming() -> io::Result<Option<(super::Desktop, Self::Receipt)>> {
        incoming()
    }

    fn ready(receipt: Self::Receipt) -> io::Result<()> {
        receipt.ready()
    }

    fn cancelled(error: &io::Error) -> bool {
        error.raw_os_error() == Some(1223)
    }

    fn relaunch(
        win: &super::Window,
        desktop: super::Desktop,
    ) -> impl Future<Output = io::Result<()>> + Send + 'static {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let hwnd = HasWindowHandle::window_handle(win)
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);
        async move { relaunch(serde_json::to_vec(&desktop)?, hwnd) }
    }
}

const FLAG: &str = "--admin-restart";
const MAX_FRAME: usize = 16 * 1024 * 1024;
const READY: u8 = 1;

fn elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| token_elevation().unwrap_or(false))
}

fn token_elevation() -> io::Result<bool> {
    // SAFETY: GetCurrentProcess returns a borrowed pseudo handle.
    process_elevation(unsafe { GetCurrentProcess() })
}

pub(crate) fn elevated_process(pid: u32) -> bool {
    query_process(pid)
        .and_then(|process| process_elevation(process.as_raw_handle()))
        .unwrap_or(false)
}

fn process_elevation(process: windows_sys::Win32::Foundation::HANDLE) -> io::Result<bool> {
    let mut raw = null_mut();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0;
    // SAFETY: the process handle is borrowed. Only the query token is owned.
    unsafe {
        check(OpenProcessToken(process, TOKEN_QUERY, &mut raw))?;
        let token = OwnedHandle::from_raw_handle(raw);
        check(GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        ))?;
    }
    Ok(elevation.TokenIsElevated != 0)
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn send(pipe: &mut File, data: &[u8]) -> io::Result<()> {
    if data.len() > MAX_FRAME {
        return Err(ErrorKind::FileTooLarge.into());
    }
    pipe.write_all(&(data.len() as u32).to_le_bytes())?;
    pipe.write_all(data)
}
fn receive(pipe: &mut File, limit: usize) -> io::Result<Vec<u8>> {
    let mut size = [0; 4];
    pipe.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if len > limit {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; len];
    pipe.read_exact(&mut data)?;
    Ok(data)
}

fn pipe_name(key: &str) -> String {
    format!(r"\\.\pipe\Itinavis-Restart-{key}")
}
fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn create_pipe(key: &str) -> io::Result<File> {
    let name = wide(OsStr::new(&pipe_name(key)));
    // SAFETY: local, single-instance duplex byte pipe. Default token ACL, no inheritance.
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            65536,
            0,
            null(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: unique live handle returned by CreateNamedPipeW.
    Ok(unsafe { File::from_raw_handle(raw) })
}

fn accept(pipe: &File, pid: u32) -> io::Result<()> {
    let handle = pipe.as_raw_handle();
    let start = Instant::now();
    loop {
        // SAFETY: synchronous, nonblocking pipe stays open throughout connection.
        if unsafe { ConnectNamedPipe(handle, null_mut()) } != 0 {
            break;
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error().map(|n| n as u32) {
            Some(ERROR_PIPE_CONNECTED) => break,
            Some(ERROR_PIPE_LISTENING) if start.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => return Err(error),
        }
    }
    let mut actual = 0;
    // SAFETY: both calls borrow the live handle and valid local storage.
    unsafe {
        check(GetNamedPipeClientProcessId(handle, &mut actual))?;
        if actual != pid || pid == 0 {
            return Err(ErrorKind::PermissionDenied.into());
        }
        check(SetNamedPipeHandleState(handle, &PIPE_WAIT, null(), null()))
    }
}

fn query_process(pid: u32) -> io::Result<OwnedHandle> {
    // SAFETY: this opens a non-inheritable process handle for queries only.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcess returned an owned non-null process handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn verify_server(pipe: &File) -> io::Result<()> {
    let mut pid = 0;
    // SAFETY: valid connected pipe and writable PID output.
    unsafe { check(GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid))? };
    let process = query_process(pid)?;
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // SAFETY: the output buffer has exactly len UTF-16 code units.
    unsafe {
        check(QueryFullProcessImageNameW(
            process.as_raw_handle(),
            0,
            path.as_mut_ptr(),
            &mut len,
        ))?;
    }
    let host = PathBuf::from(OsString::from_wide(&path[..len as usize]));
    if host.canonicalize()? != env::current_exe()?.canonicalize()? {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn connect(key: &str) -> io::Result<File> {
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS)
        .open(pipe_name(key))?;
    verify_server(&pipe)?;
    Ok(pipe)
}

fn random_key() -> io::Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut nonce = [0; 16];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| ErrorKind::Other)?;
    Ok(format!("{:032x}", u128::from_le_bytes(nonce)))
}

pub(crate) struct Acknowledge(File);

impl Acknowledge {
    pub(crate) fn ready(mut self) -> io::Result<()> {
        self.0.write_all(&[READY])
    }
}

/// A normal launch, including a manual Run as administrator, has no handoff.
fn incoming() -> io::Result<Option<(super::Desktop, Acknowledge)>> {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(FLAG)) {
        return Ok(None);
    }
    let key = args
        .next()
        .and_then(|v| v.into_string().ok())
        .ok_or(ErrorKind::InvalidInput)?;
    if args.next().is_some() || !elevated() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut pipe = connect(&key)?;
    let desktop = serde_json::from_slice(&receive(&mut pipe, MAX_FRAME)?)?;
    Ok(Some((desktop, Acknowledge(pipe))))
}

fn relaunch(data: Vec<u8>, hwnd: isize) -> io::Result<()> {
    if elevated() || data.len() > MAX_FRAME {
        return Err(ErrorKind::InvalidInput.into());
    }
    let key = random_key()?;
    let pipe = create_pipe(&key)?;
    let path = env::current_exe()?;
    let process = launch_elevated(&path, OsStr::new(&format!("{FLAG} {key}")), hwnd)?;
    deliver(pipe, &process, &data)
}

pub(crate) fn run_installer(exe: &Path, parameters: &OsStr) -> io::Result<u32> {
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    };

    let process = launch_elevated(exe, parameters, 0)?;
    let mut code = 0;
    // SAFETY: the owned process handle outlives both calls and code is writable.
    unsafe {
        if WaitForSingleObject(process.as_raw_handle(), INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(code)
}

/// Only for trusted executables and parameters constructed by Itinavis.
fn launch_elevated(path: &Path, parameters: &OsStr, hwnd: isize) -> io::Result<OwnedHandle> {
    let exe = wide(path.as_os_str());
    let cwd = wide(path.parent().ok_or(ErrorKind::InvalidInput)?.as_os_str());
    let params = wide(parameters);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: hwnd as _,
        lpVerb: windows_sys::w!("runas"),
        lpFile: exe.as_ptr(),
        lpDirectory: cwd.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: all three terminated strings remain live through the synchronous call.
    unsafe {
        // Some shell extensions require COM. Balance only successful calls on
        // this worker, including S_FALSE if its apartment already existed.
        let initialized = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let result = check(ShellExecuteExW(&mut info));
        if initialized {
            CoUninitialize();
        }
        result?;
    }
    if info.hProcess.is_null() {
        return Err(ErrorKind::NotConnected.into());
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS transfers the returned handle to us.
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}

fn deliver(mut pipe: File, process: &impl AsRawHandle, data: &[u8]) -> io::Result<()> {
    // SAFETY: process is kept alive through the PID check.
    let pid = unsafe { GetProcessId(process.as_raw_handle()) };
    accept(&pipe, pid)?;
    send(&mut pipe, data)?;
    let start = Instant::now();
    loop {
        let mut available = 0;
        // SAFETY: both handles are borrowed and open throughout the wait.
        unsafe {
            check(PeekNamedPipe(
                pipe.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            ))?;
            if WaitForSingleObject(process.as_raw_handle(), 0) != WAIT_TIMEOUT {
                return Err(ErrorKind::BrokenPipe.into());
            }
        }
        if available > 0 {
            let mut answer = [0];
            pipe.read_exact(&mut answer)?;
            return if answer == [READY] {
                Ok(())
            } else {
                Err(ErrorKind::InvalidData.into())
            };
        }
        if start.elapsed() > Duration::from_secs(30) {
            return Err(ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::windows::process::CommandExt, process::Command};

    #[test]
    #[ignore = "Launched by the handoff test without raising privileges"]
    fn handoff_child() {
        let mut pipe = connect(&env::var("ITINAVIS_TEST_PIPE").unwrap()).unwrap();
        let data = receive(&mut pipe, MAX_FRAME).unwrap();
        if data == b"cancel" {
            return;
        }
        assert_eq!(data, "пример".repeat(9000).as_bytes());
        Acknowledge(pipe).ready().unwrap();
        std::thread::sleep(Duration::from_millis(200));
    }

    #[test]
    fn handoff_requires_an_acknowledged_new_window() {
        assert_eq!(token_elevation().unwrap(), elevated());
        assert!(connect("invalid").is_err());
        for cancel in [false, true] {
            let key = random_key().unwrap();
            let pipe = create_pipe(&key).unwrap();
            let mut child = Command::new(env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "administrator::windows::tests::handoff_child",
                ])
                .env("ITINAVIS_TEST_PIPE", key)
                .creation_flags(0x0800_0000)
                .spawn()
                .unwrap();
            let data = if cancel {
                "cancel".to_owned()
            } else {
                "пример".repeat(9000)
            };
            let result = deliver(pipe, &child, data.as_bytes());
            assert!(child.wait().unwrap().success());
            assert_eq!(result.is_err(), cancel, "{result:?}");
        }
    }
}
