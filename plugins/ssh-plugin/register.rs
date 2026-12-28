#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;
#[path = "../../sdk/native/ssh.rs"]
pub mod ssh;
use ssh::*;

fn handler(op: u32, key: u64) -> u64 {
    match (op, key) {
        // A PTY has one visible output stream. Keep keyboard input responsive
        // while bounding the backlog of larger server-to-terminal packets.
        (CHANNEL, PTY) => MERGE_EXTENDED | (256 << INPUT_SHIFT) | (64 << OUTPUT_SHIFT),
        (CHANNEL, EXEC) => SEPARATE_EXTENDED,
        _ => 0,
    }
}

fn bytes(op: u32, input: &[u8]) -> u64 {
    if op != SIGNAL_STATUS {
        return 0;
    }
    // Conventional shell codes for the symbolic names sent by SSH servers.
    // Never invent a successful exit for a vendor-specific signal.
    let number = match input {
        b"HUP" => 1,
        b"INT" => 2,
        b"QUIT" => 3,
        b"ILL" => 4,
        b"ABRT" => 6,
        b"FPE" => 8,
        b"KILL" => 9,
        b"SEGV" => 11,
        b"PIPE" => 13,
        b"ALRM" => 14,
        b"TERM" => 15,
        _ => return 0,
    };
    128 + number
}

register! {
    Ssh, 3,
    metadata: include_bytes!("metadata.json"),
    requires: [],
    optional: [Terminal, Sftp],
    schemes: ["ssh"],
    commands: ["key", "exec"],
    menu: [QuickConnect, AgentKeys, SavedCredentials, CreateSshKey, ConvertSshKey, CertificateKey, PublicKeyAssistant, ChangePassword],
    handler: handler,
    bytes: bytes,
}
