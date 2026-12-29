//! SSH provider. Every connection, key exchange, PTY and pending operation is
//! owned here. The host sees only handles and versioned SDK messages.
include!("../register.rs");
itinavis_plugins::export_host_bridge!();
itinavis_fs_sdk::export_filesystem!(request);

use itinavis_fs_sdk::{Reply, get, store};
use itinavis_ssh::{ConnectError as Error, Connection, SudoPassword, Terminal};
use itinavis_ssh_api::wire::{self, ConnectError, Request};
use itinavis_terminal::{Emulation, Session};
use std::{io, sync::Mutex};
mod channel;
mod login;

fn failure(err: Error) -> ConnectError {
    use Error::*;
    match err {
        UnknownKey(k) => ConnectError::UnknownKey(k),
        ChangedKey(k) => ConnectError::ChangedKey(k),
        BlockedRotation {
            fingerprint,
            reason,
        } => ConnectError::BlockedRotation {
            fingerprint,
            reason,
        },
        RevokedKey(k) => ConnectError::RevokedKey(k),
        Authentication => ConnectError::Authentication,
        Cancelled => ConnectError::Cancelled,
        NoIdentity => ConnectError::NoIdentity,
        UnlockKey => ConnectError::UnlockKey,
        KeyUnavailable => ConnectError::KeyUnavailable,
        Rejected(reason) => ConnectError::Rejected(reason.to_owned()),
        SudoUnavailable => ConnectError::SudoUnavailable,
        SudoDenied => ConnectError::SudoDenied,
        InvalidForward(port) => ConnectError::InvalidForward(port),
        LocalForward(port) => ConnectError::LocalForward(port),
        RemoteForward(port) => ConnectError::RemoteForward(port),
        Ssh(e) => ConnectError::Ssh(e.to_string()),
        Keys(e) => ConnectError::Keys(e.to_string()),
        Io(e) => ConnectError::Io(e),
    }
}
fn result<T: serde::Serialize>(result: Result<T, Error>) -> io::Result<Reply> {
    Reply::json(result.map_err(failure))
}

fn request(id: u64, bytes: &[u8]) -> io::Result<Reply> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    match bytes {
        [wire::KEY_FILE, data @ ..] if id == 0 => {
            let (metadata, secrets) = std::str::from_utf8(data)
                .map_err(|_| invalid())?
                .split_once('\0')
                .ok_or_else(invalid)?;
            let (old, new) = secrets.split_once('\0').ok_or_else(invalid)?;
            let (op, path): (wire::KeyFile, std::path::PathBuf) =
                serde_json::from_str(metadata).map_err(|_| invalid())?;
            return result(itinavis_ssh::write_key_file(op, &path, old, new));
        }
        [wire::ADD_IDENTITY, data @ ..] if id == 0 => {
            let (passphrase, text) = std::str::from_utf8(data)
                .map_err(|_| invalid())?
                .split_once('\0')
                .ok_or_else(invalid)?;
            return result(itinavis_ssh::add_identity(text, passphrase));
        }
        [wire::KEY_FINGERPRINT, data @ ..] => {
            return result(Ok(itinavis_ssh::key_fingerprint(
                std::str::from_utf8(data).map_err(|_| invalid())?,
            )));
        }
        [wire::UNLOCK_KEY, ..] | [wire::UNLOCK_FAILED] => {
            let key = if bytes[0] == wire::UNLOCK_KEY {
                let text = std::str::from_utf8(&bytes[1..]).map_err(|_| invalid())?;
                Some(zeroize::Zeroizing::new(text.to_owned()))
            } else {
                None
            };
            return result(get::<login::Pending>(id)?.next(Some(wire::Response::Unlock(key))));
        }
        _ => {}
    }
    if bytes.first().is_some_and(|b| *b < 32) {
        let term = get::<Terminal>(id)?;
        let reply = match bytes {
            [wire::SEND, data @ ..] => {
                term.send(data.to_vec())?;
                Vec::new()
            }
            [wire::RESIZE, a, b, c, d] => {
                term.resize(u16::from_le_bytes([*a, *b]), u16::from_le_bytes([*c, *d]))?;
                Vec::new()
            }
            [wire::READ] => term.output().recv_blocking().unwrap_or_default(),
            [wire::CLOSE] => {
                term.output().close();
                Vec::new()
            }
            [wire::WRITABLE] => vec![u8::from(term.can_send())],
            [wire::SESSION_END] => return Reply::json(term.end_reason()),
            [wire::CONNECTION_LOG] => return Reply::json(term.connection_log()),
            [wire::STATUS] => term
                .exit_code()
                .map(|n| n.to_le_bytes().to_vec())
                .unwrap_or_default(),
            _ => return Err(invalid()),
        };
        return Ok(Reply::Json(reply));
    }
    match serde_json::from_slice(bytes).map_err(|_| invalid())? {
        Request::AgentKeys => result(itinavis_ssh::agent_keys(None)),
        Request::UnloadIdentity(fp) => result(itinavis_ssh::agent_keys(Some(&fp))),
        Request::PublicKey(path) => result(itinavis_ssh::public_key_fingerprint(&path)),
        Request::Open(o) => {
            let via = if id == 0 {
                None
            } else {
                Some(get::<Connection>(id)?)
            };
            Reply::object(login::Pending::start(*o, via)?)
        }
        Request::Next(answer) => result(get::<login::Pending>(id)?.next(answer)),
        Request::Waiting => result(get::<login::Pending>(id)?.waiting()),
        Request::Closed => result(Ok(get::<Connection>(id)?.is_closed())),
        Request::Files => result(get::<Connection>(id)?.files().map(channel::publish)),
        Request::Sudo => result(get::<Connection>(id)?.sudo_files().map(channel::publish)),
        Request::SudoPrompt => result(
            get::<Connection>(id)?
                .sudo_prompt()
                .map(|prompt| store(Mutex::new(Some(prompt)))),
        ),
        Request::Authorize(pass) => {
            let prompt = get::<Mutex<Option<SudoPassword>>>(id)?
                .lock()
                .map_err(|_| invalid())?
                .take()
                .ok_or_else(invalid)?;
            result(prompt(&pass).map(channel::publish))
        }
        Request::Terminal(name, cols, rows) => {
            let mode = Emulation::ALL
                .into_iter()
                .find(|e| e.term() == name)
                .ok_or_else(invalid)?;
            result(
                get::<Connection>(id)?
                    .terminal_with_size(mode, cols, rows)
                    .map(store),
            )
        }
        Request::Execute(cmd, timeout) => result(get::<Connection>(id)?.execute(&cmd, timeout)),
    }
}
