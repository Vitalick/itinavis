use super::*;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawSocket;
use windows_sys::Win32::{
    Networking::WinSock::{SIO_AF_UNIX_GETPEERPID, WSAIoctl},
    Storage::FileSystem::GetShortPathNameW,
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

pub(super) struct Native;

fn socket_root(roots: impl IntoIterator<Item = PathBuf>) -> io::Result<PathBuf> {
    // Winsock limits the entire socket path, including the terminating NUL,
    // to 108 UTF-8 bytes. Leave room for the random directory and socket.
    let fits = |root: &Path| root.as_os_str().len() + PREFIX.len() + ID_LENGTH + 4 < 108;
    for root in roots {
        if fits(&root) {
            return Ok(root);
        }
        let path: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
        let mut short = vec![0; path.len()];
        // SAFETY: path is terminated and short has exactly the requested capacity.
        let len =
            unsafe { GetShortPathNameW(path.as_ptr(), short.as_mut_ptr(), short.len() as u32) }
                as usize;
        if len != 0 && len < short.len() {
            let short = PathBuf::from(std::ffi::OsString::from_wide(&short[..len]));
            if fits(&short) {
                return Ok(short);
            }
        }
    }
    Err(io::ErrorKind::InvalidFilename.into())
}

impl DesktopInstance for Native {
    fn socket_root() -> io::Result<PathBuf> {
        // Prefer the local cache. If long paths have no 8.3 aliases, the
        // profile root can still fit without relying on a shared TEMP folder.
        socket_root([dirs::cache_dir(), dirs::home_dir()].into_iter().flatten())
    }

    fn folder_bytes(folder: &Path) -> Vec<u8> {
        folder
            .as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn folder(bytes: Vec<u8>) -> io::Result<PathBuf> {
        let words: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        if bytes.len() % 2 != 0 || words.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(std::ffi::OsString::from_wide(&words).into())
    }

    fn allow_activation(stream: &UnixStream) {
        if let Some(pid) = peer_pid(stream) {
            // SAFETY: the foreground permission takes only the process identifier.
            unsafe { AllowSetForegroundWindow(pid) };
        }
    }

    fn can_open_target(stream: &UnixStream) -> bool {
        // A non-elevated launcher may request an empty window, but cannot
        // tell an elevated desktop to visit a path or connect to a server.
        !crate::administrator::active()
            || peer_pid(stream).is_some_and(crate::administrator::elevated_process)
    }
}

fn peer_pid(stream: &UnixStream) -> Option<u32> {
    let (mut pid, mut written) = (0u32, 0u32);
    // SAFETY: the connected socket and both output buffers are borrowed for
    // the synchronous call. The PID comes from Winsock, never from the peer.
    let result = unsafe {
        WSAIoctl(
            stream.as_raw_socket() as usize,
            SIO_AF_UNIX_GETPEERPID,
            std::ptr::null(),
            0,
            std::ptr::from_mut(&mut pid).cast(),
            size_of::<u32>() as u32,
            &mut written,
            std::ptr::null_mut(),
            None,
        )
    };
    // Winsock can leave the byte count at zero even when it fills the PID.
    (result == 0 && pid != 0 && pid != u32::MAX).then_some(pid)
}

#[test]
fn socket_identifies_both_processes_for_activation_and_elevation() {
    let root = Native::socket_root().unwrap();
    let long = root.join("目录".repeat(32));
    assert_eq!(socket_root([long, root.clone()]).unwrap(), root);
    let temp = tempfile::tempdir_in(root).unwrap();
    let path = temp.path().join("ui");
    let listener = UnixListener::bind(&path).unwrap();
    let client = UnixStream::connect(&path).unwrap();
    let (server, _) = listener.accept().unwrap();
    let pid = std::process::id();
    assert_eq!(peer_pid(&server), Some(pid));
    assert_eq!(peer_pid(&client), Some(pid));
    assert_eq!(
        crate::administrator::elevated_process(pid),
        crate::administrator::active()
    );
    assert!(!crate::administrator::elevated_process(0));
}
