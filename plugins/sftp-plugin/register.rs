#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;
#[path = "../../sdk/native/sftp.rs"]
mod sftp;
use sftp::*;

fn handler(op: u32, key: u64) -> u64 {
    match (op, key) {
        (STATUS, 1) => UNEXPECTED_EOF,
        (STATUS, 2) => NOT_FOUND,
        (STATUS, 3) => PERMISSION_DENIED,
        (STATUS, 5) => INVALID_DATA,
        (STATUS, 6) => NOT_CONNECTED,
        (STATUS, 7) => CONNECTION_LOST,
        (STATUS, 8) => UNSUPPORTED,
        // SSH_FX_FAILURE has no specific meaning. Do not guess from text.
        _ => 0,
    }
}

fn bytes(op: u32, input: &[u8]) -> u64 {
    match (op, input) {
        // OpenSSH copy-data v1. Keep requests short enough for cancellation.
        (COPY_DATA, b"1") => 2 * 1024 * 1024,
        _ => 0,
    }
}

register! {
    Sftp, 3,
    metadata: include_bytes!("metadata.json"),
    requires: [Ssh, Files],
    optional: [Transfers],
    schemes: ["sftp"],
    commands: ["sftp"],
    menu: [],
    handler: handler,
    bytes: bytes,
}
