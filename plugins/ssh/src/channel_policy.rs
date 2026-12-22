//! Resolve a policy once before opening each channel, outside the data path.
#[path = "../../../sdk/native/ssh.rs"]
mod abi;

use crate::host::{Plugin, dispatch, dispatch_bytes};
use russh::Sig;
use std::io;

pub(super) struct Pty {
    pub input: usize,
    pub output: usize,
    pub merge_extended: bool,
}

pub(super) fn pty() -> io::Result<Pty> {
    let reply = dispatch(Plugin::Ssh, abi::CHANNEL, abi::PTY)?;
    let input = (reply >> abi::INPUT_SHIFT) & 0xffff;
    let output = reply >> abi::OUTPUT_SHIFT;
    if !(1..=1024).contains(&input) || !(1..=256).contains(&output) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid SSH channel capacity",
        ));
    }
    let merge_extended = match reply & 0xff {
        abi::MERGE_EXTENDED => true,
        abi::IGNORE_EXTENDED => false,
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    Ok(Pty {
        input: input as usize,
        output: output as usize,
        merge_extended,
    })
}

pub(super) enum Extended {
    Stdout,
    Stderr,
    Ignore,
}

pub(super) fn exec() -> io::Result<Extended> {
    match dispatch(Plugin::Ssh, abi::CHANNEL, abi::EXEC)? {
        abi::MERGE_EXTENDED => Ok(Extended::Stdout),
        abi::SEPARATE_EXTENDED => Ok(Extended::Stderr),
        abi::IGNORE_EXTENDED => Ok(Extended::Ignore),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

pub(super) fn signal_name(signal: &Sig) -> &str {
    match signal {
        Sig::ABRT => "ABRT",
        Sig::ALRM => "ALRM",
        Sig::FPE => "FPE",
        Sig::HUP => "HUP",
        Sig::ILL => "ILL",
        Sig::INT => "INT",
        Sig::KILL => "KILL",
        Sig::PIPE => "PIPE",
        Sig::QUIT => "QUIT",
        Sig::SEGV => "SEGV",
        Sig::TERM => "TERM",
        Sig::USR1 => "USR1",
        Sig::Custom(name) => name.as_str(),
    }
}

pub(super) fn signal_status(signal: &Sig) -> Option<u32> {
    let name = signal_name(signal);
    let status = dispatch_bytes(Plugin::Ssh, abi::SIGNAL_STATUS, name.as_bytes()).ok()?;
    (129..=255).contains(&status).then_some(status as u32)
}
