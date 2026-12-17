//! Read-only shortcuts for metadata and literal search on SSH/SFTP sessions. The
//! command never contains user data. Shells without POSIX read or servers
//! without GNU find can use the normal SFTP traversal instead.
use super::{ChannelMsg, ConnectError, Connection, channel_policy};
use itinavis_ssh_api::channel::{
    SEARCH_FILES, SEARCH_LIMIT, ScanFailure, TREE_LIMIT, TREE_PATH_LIMIT,
};
use std::{io, time::Duration};
use tokio::time::{Instant, sleep, sleep_until, timeout};

const INVENTORY: &str =
    r#"IFS= read -r path && LC_ALL=C find -P "$path" -printf '%y\0%s\0%T@\0%P\0'"#;

// v2 adds mode, uid and gid in the timestamp field. Keep the v1 wire format
// for older consumers. Only a decimal bound and a validated path reach stdin.
const INVENTORY_V2: &str = r#"
export LC_ALL=C
IFS= read -r levels && IFS= read -r path || exit 1
command -v find >/dev/null || exit 120
set --
if [ "$levels" != 0 ]; then set -- -maxdepth "$levels"; fi
find -P "$path" "$@" -printf '%y\0%s\0%T@ %m %U %G\0%P\0'
"#;

// A plain du -s includes directory entries and links. Batch only regular
// files into GNU du (logical bytes, hard links per name, NUL framing).
// Reduce on the server and require find's success marker. Reject totals
// outside awk's exact integer range. The last shallow inventory lets the
// SFTP provider check that exec and the subsystem agree on the root.
const DU: &str = r#"
IFS= read -r path || exit 1
export LC_ALL=C
command -v find >/dev/null || exit 120
command -v du >/dev/null || exit 121
command -v tr >/dev/null && command -v awk >/dev/null || exit 123
{
    find -P "$path" -type d -printf 'D\0' -o -type l -o -type f -exec du -bl0 -- {} + -o -printf 'X\0' &&
        printf 'OK\0'
} | tr '\n\000' '?\n' | awk '
    BEGIN { FS = "\t" }
    $0 == "D" { dirs++; next }
    $0 == "X" { skipped++; next }
    $0 == "OK" { done = 1; next }
    $1 ~ /^[0-9]+$/ && NF > 1 { bytes += $1; files++; next }
    { exit 1 }
    END {
        if (!done || !dirs || bytes >= 9007199254740992) exit 1
        printf "%.0f %.0f %.0f %.0f\n", bytes, files, dirs, skipped
    }
' || exit 1
find -P "$path" -maxdepth 1 -printf '%y\0%s\0%T@\0%P\0'
"#;

// Fixed command only. Neither paths nor the query are shell source. Keep
// the literal off process command lines too, using grep's stdin pattern file.
// The request contains only preselected absolute paths from the verified tree.
// Omit symlinks, unreadable files and uncertain encodings from definitive
// results. C locale folds ASCII only; non-ASCII misses need client verification.
const GREP: &str = r#"
LC_ALL=C
export LC_ALL
command -v grep >/dev/null || exit 122
IFS= read -r mode && IFS= read -r needle || exit 2
set --
while IFS= read -r file; do
    part=$file
    while [ -n "$part" ] && [ ! -L "$part" ]; do part=${part%/*}; done
    if [ -n "$part" ]; then
        continue
    elif [ ! -f "$file" ] || [ ! -r "$file" ]; then
        printf '%s\n' "$file"
    else
        set -- "$@" "$file"
    fi
done
printf 'matches\n'
if [ "$#" -gt 0 ]; then
    flags=-alF
    if [ "$mode" != exact ]; then flags=-ailF; fi
    printf '%s\n' "$needle" | grep "$flags" -f - -- "$@" || [ "$?" = 1 ] || exit 2
fi
printf 'verify\n'
if [ "$#" -gt 0 ]; then
    grep -alF -e "$(printf '\377\376')" -e "$(printf '\376\377')" -- "$@" || [ "$?" = 1 ] || exit 2
fi
printf 'fold\n'
if [ "$#" -gt 0 ]; then
    case "$mode" in
        unicode) grep -al '[^[:cntrl:][:print:]]' -- "$@" || [ "$?" = 1 ] || exit 2 ;;
        ascii) grep -alF -e 'K' -e 'ſ' -- "$@" || [ "$?" = 1 ] || exit 2 ;;
    esac
fi
printf 'done\n'
"#;

fn validate_path(path: &str) -> io::Result<()> {
    if path.len() > TREE_PATH_LIMIT
        || !path.starts_with('/')
        || path.contains(['\0', '\r', '\n', '\\'])
        || path != "/" && path[1..].split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn input(path: &str) -> io::Result<Vec<u8>> {
    validate_path(path)?;
    let mut line = path.as_bytes().to_vec();
    line.push(b'\n');
    Ok(line)
}

fn validate_search(request: &str) -> io::Result<()> {
    let invalid = io::ErrorKind::InvalidInput;
    if request.len() > SEARCH_LIMIT || request.contains(['\0', '\r']) || !request.ends_with('\n') {
        return Err(invalid.into());
    }
    let mut lines = request.lines();
    if !matches!(lines.next(), Some("exact" | "ascii" | "unicode")) {
        return Err(invalid.into());
    }
    let text = lines.next().ok_or(invalid)?;
    if text.is_empty() || text.len() > TREE_PATH_LIMIT {
        return Err(invalid.into());
    }
    let mut count = 0;
    for path in lines {
        count += 1;
        if path == "/" || count > SEARCH_FILES {
            return Err(invalid.into());
        }
        validate_path(path)?;
    }
    if count == 0 {
        return Err(invalid.into());
    }
    Ok(())
}

// Keep the same future pinned while polling cancellation, including during
// channel setup and on an idle remote. Never resubmit the command.
async fn checked<T>(
    work: impl Future<Output = Result<T, ConnectError>>,
    deadline: Instant,
    check: &dyn Fn() -> io::Result<()>,
) -> Result<T, ConnectError> {
    let mut work = std::pin::pin!(work);
    loop {
        check()?;
        tokio::select! {
            biased;
            _ = sleep_until(deadline) => return Err(io::Error::from(io::ErrorKind::TimedOut).into()),
            _ = sleep(Duration::from_millis(80)) => (),
            result = &mut work => return result,
        }
    }
}

// Only classify bounded, C-locale stderr. It may contain sensitive file
// names and terminal escapes, so never send it to the UI or logs.
fn stderr_reason(bytes: &[u8]) -> ScanFailure {
    let line = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    if line.contains("Permission denied") || line.contains("Operation not permitted") {
        ScanFailure::Permission
    } else if line.contains("No such file or directory") {
        ScanFailure::MissingFile
    } else if [
        "unrecognized option",
        "invalid option",
        "unknown predicate",
        "unrecognized:",
        "unknown option",
        "unrecognized format directive",
    ]
    .iter()
    .any(|phrase| line.contains(phrase))
    {
        ScanFailure::UnsupportedOptions
    } else {
        ScanFailure::CommandFailed
    }
}

fn exit_reason(status: u32) -> ScanFailure {
    match status {
        120 => ScanFailure::MissingFind,
        121 => ScanFailure::MissingDu,
        122 => ScanFailure::MissingGrep,
        123 => ScanFailure::MissingHelper,
        126 => ScanFailure::Permission,
        127 => ScanFailure::MissingCommand,
        _ => ScanFailure::CommandFailed,
    }
}

impl Connection {
    pub fn stream_inventory(
        &self,
        path: &str,
        levels: u32,
        check: &dyn Fn() -> io::Result<()>,
        emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), ConnectError> {
        validate_path(path)?;
        self.stream_scan(
            INVENTORY_V2,
            format!("{levels}\n{path}\n").as_bytes(),
            check,
            emit,
        )
    }

    /// Fetch only a size summary and enough metadata to verify the root.
    pub fn stream_du(
        &self,
        path: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), ConnectError> {
        self.stream_scan(DU, &input(path)?, check, emit)
    }

    /// Stream one inventory over a fresh, unprivileged exec channel. The
    /// caller must discard all bytes unless the entire request succeeds.
    pub fn stream_tree(
        &self,
        path: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), ConnectError> {
        self.stream_scan(INVENTORY, &input(path)?, check, emit)
    }

    /// Execute a bounded literal search on an unprivileged exec channel.
    pub fn stream_search(
        &self,
        request: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), ConnectError> {
        validate_search(request)?;
        self.stream_scan(GREP, request.as_bytes(), check, emit)
    }

    fn stream_scan(
        &self,
        command: &'static str,
        input: &[u8],
        check: &dyn Fn() -> io::Result<()>,
        mut emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), ConnectError> {
        channel_policy::exec()?;
        self.runtime.block_on(async {
            let deadline = Instant::now() + Duration::from_secs(30);
            let mut channel = checked(
                async { Ok(self.ssh.channel_open_session().await?) },
                deadline,
                check,
            )
            .await?;
            let request = async {
                channel.exec(true, command.as_bytes()).await?;
                let mut started = false;
                let mut eof = false;
                let mut success = false;
                let mut left = TREE_LIMIT;
                while let Some(message) = channel.wait().await {
                    match message {
                        ChannelMsg::Success if !started => {
                            started = true;
                            channel.data(input).await?;
                            channel.eof().await?;
                        }
                        ChannelMsg::Data { data } if started && !eof => {
                            left = left
                                .checked_sub(data.len())
                                .ok_or_else(|| io::Error::from(io::ErrorKind::FileTooLarge))?;
                            emit(&data)?;
                        }
                        ChannelMsg::Eof if started => eof = true,
                        ChannelMsg::ExitStatus { exit_status: 0 } if started => success = true,
                        ChannelMsg::WindowAdjusted { .. } => {}
                        ChannelMsg::Close => break,
                        ChannelMsg::ExtendedData { data, .. } => {
                            return Err(io::Error::other(stderr_reason(&data)).into());
                        }
                        ChannelMsg::ExitStatus { exit_status } => {
                            return Err(io::Error::other(exit_reason(exit_status)).into());
                        }
                        ChannelMsg::Failure => {
                            return Err(io::Error::other(ScanFailure::Rejected).into());
                        }
                        _ => return Err(io::Error::other(ScanFailure::CommandFailed).into()),
                    }
                }
                if !success || !eof || left == TREE_LIMIT {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
                }
                Ok(())
            };
            let result = checked(request, deadline, check).await;
            let _ = timeout(Duration::from_secs(1), channel.close()).await;
            result
        })
    }

    // The test transport builds the SFTP provider directly, without a DLL.
    #[cfg(test)]
    pub(crate) fn du(
        &self,
        path: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.stream_du(path, check, emit).map_err(|e| match e {
            ConnectError::Io(error) => error,
            other => io::Error::other(other),
        })
    }

    #[cfg(test)]
    pub(crate) fn search(
        &self,
        request: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.stream_search(request, check, emit)
            .map_err(|e| match e {
                ConnectError::Io(error) => error,
                other => io::Error::other(other),
            })
    }

    #[cfg(test)]
    pub(crate) fn tree(
        &self,
        path: &str,
        levels: Option<u32>,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.stream_inventory(path, levels.unwrap_or(0), check, emit)
            .map_err(|e| match e {
                ConnectError::Io(error) => error,
                other => io::Error::other(other),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_structured_and_do_not_include_remote_paths() {
        assert_eq!(
            stderr_reason(b"find: /sensitive: Permission denied"),
            ScanFailure::Permission
        );
        assert_eq!(
            stderr_reason(b"find: unrecognized option: -printf"),
            ScanFailure::UnsupportedOptions
        );
        assert_eq!(
            stderr_reason(b"unknown diagnostic"),
            ScanFailure::CommandFailed
        );
        for (status, reason) in [
            (120, ScanFailure::MissingFind),
            (121, ScanFailure::MissingDu),
            (122, ScanFailure::MissingGrep),
        ] {
            assert_eq!(exit_reason(status), reason);
            assert_eq!(ScanFailure::from_code(reason as u32), Some(reason));
        }
        assert_eq!(ScanFailure::from_code(0), None);
        assert_eq!(
            ScanFailure::from_code(u32::MAX),
            Some(ScanFailure::Unreported)
        );
    }

    #[test]
    fn search_accepts_literal_shell_characters_and_refuses_unframed_data() {
        assert!(validate_search("exact\n  -e ' $(foo) \\.* \n/tmp/$HOME\n").is_ok());
        for request in [
            "exact\n\n/a\n",
            "exact\nx\n",
            "exact\nx\n/a",
            "exact\nx\n/a\n-b\n",
            "ascii\nx\n/../a\n",
            "exact\nx\n/a\0b\n",
            "other\nx\n/a\n",
        ] {
            assert!(validate_search(request).is_err(), "{request:?}");
        }
    }

    #[test]
    fn paths_are_one_literal_line_on_stdin() {
        for path in ["/", "/-name", "/dir with spaces/ $HOME; '\"\u{2603} $(id) "] {
            assert_eq!(input(path).unwrap(), format!("{path}\n").as_bytes());
        }
        for path in [
            "", "file", "//root", "/../root", "/x/./y", "/x/", "/x\ny", "/x\r", "/x\0",
        ] {
            assert_eq!(input(path).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[tokio::test]
    async fn cancellation_interrupts_an_idle_operation() {
        let polled = std::cell::Cell::new(false);
        let result = checked::<()>(
            std::future::pending(),
            Instant::now() + Duration::from_secs(10),
            &|| {
                if polled.replace(true) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            },
        )
        .await;
        assert!(
            matches!(result, Err(ConnectError::Io(e)) if e.kind() == io::ErrorKind::Interrupted)
        );
    }
}
