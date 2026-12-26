//! Session format policy shared by registration and the XML reader.
//! The host validates profile settings and retains control of credentials and host trust.
#[path = "../../sdk/native/import.rs"]
pub mod format;
#[path = "../../sdk/native/plugin.rs"]
#[macro_use]
pub mod sdk;

use format::*;
use sdk::symbol;

register! {
    Import, 3,
    metadata: include_bytes!("metadata.json"),
    sidebar: include_bytes!("sidebar.json"),
    requires: [],
    optional: [Ssh, Sftp, Ftp, S3],
    schemes: [],
    commands: [],
    menu: [Import, ImportXml, Undo],
    handler: route,
    bytes: translate,
}

pub fn route(operation: u32, key: u64) -> u64 {
    if operation != CHOOSE {
        return 0;
    }
    match channels(key) {
        (SSH, NONE | SFTP) => SSH,
        (SSH, _) => SSH | REVIEW_TRANSFER,
        (SFTP, _) | (_, SFTP) => SFTP,
        (FTP, _) | (_, FTP) => FTP,
        (FTPS, _) | (_, FTPS) => FTPS,
        (LOCAL, _) => LOCAL,
        _ => 0,
    }
}

pub fn translate(operation: u32, input: &[u8]) -> u64 {
    // Limit temporary storage even for a malformed field in a large export.
    if input.len() > 4096 {
        return 0;
    }
    let Ok(value) = std::str::from_utf8(input) else {
        return 0;
    };
    match operation {
        FORMAT => (value == VERSION) as u64,
        PROTOCOL => match value.trim().to_ascii_lowercase().as_str() {
            "ssh" | "ssh2" => SSH,
            "sftp" => SFTP,
            "ftp" => FTP,
            "ftps" => FTPS,
            "s3" => S3,
            "local shell" => LOCAL,
            "" | "none" => NONE,
            _ => 0,
        },
        COLOR => match value.trim().to_ascii_lowercase().as_str() {
            "solarized light" | "solarized-light" => symbol("terminal_solarized_light"),
            "solarized dark" | "solarized-dark" => symbol("terminal_solarized_dark"),
            "white / black" | "white on black" | "dark" | "monochrome" => symbol("terminal_dark"),
            "black / white" | "black on white" | "light" => symbol("terminal_light"),
            "green / black" | "green on black" => symbol("terminal_green"),
            "amber / black" | "amber on black" => symbol("terminal_amber"),
            _ => 0,
        },
        AUTH => {
            let names = value.to_ascii_lowercase();
            let mut methods = names.split(',').map(str::trim);
            match (methods.next(), methods.next(), methods.next()) {
                (Some("publickey"), None, None) => symbol("ssh_public_auto"),
                (Some("publickey"), Some("keyboard-interactive"), Some("password")) => {
                    symbol("ssh_prompts_auto")
                }
                (Some("password"), None, None) => symbol("ssh_only_password"),
                (Some("keyboard-interactive"), None, None) => symbol("ssh_interactive"),
                (Some("none"), None, None) => symbol("ssh_only_name"),
                _ => 0,
            }
        }
        FAMILY => match value.trim().to_ascii_lowercase().as_str() {
            "0" | "any" | "auto" => symbol("any"),
            "4" | "ipv4" => symbol("ipv4"),
            "6" | "ipv6" => symbol("ipv6"),
            _ => 0,
        },
        COMPRESSION => {
            let names = value.to_ascii_lowercase();
            let mut methods = names.split(',').map(str::trim);
            match (methods.next(), methods.next(), methods.next()) {
                (Some("none"), None, None) => symbol("off"),
                (Some("zlib@openssh.com"), Some("none"), None) => symbol("on"),
                _ => 0,
            }
        }
        HANDLED => matches!(
            value,
            "Protocol Name"
                | "Transfer Protocol Name"
                | "Hostname"
                | "Username"
                | "[SSH2] Port"
                | "Cols"
                | "Rows"
                | "Scrollback"
                | "Is Session"
                | "Emulation"
                | "Enable Xterm-256color"
                | "Credential Title"
                | "Sftp Tab Remote Directory"
                | "Initial Directory"
                | "[FTP] Port"
                | "FTP Port"
        ) as u64,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_policy_handles_dual_channels_and_marks_conflicts() {
        let select = |a: &str, b: &str| {
            let token = |name: &str| translate(PROTOCOL, name.as_bytes());
            route(CHOOSE, pair(token(a), token(b)))
        };
        assert_eq!(select(" SSH2 ", "Sftp"), SSH);
        assert_eq!(select("ssh", "ftp"), SSH | REVIEW_TRANSFER);
        assert_eq!(select("", "sftp"), SFTP);
        assert_eq!(select("", "ftps"), FTPS);
        assert_eq!(select("local shell", ""), LOCAL);
        assert_eq!(select("unknown", ""), 0);
    }

    #[test]
    fn symbol_results_are_explicit_and_never_approximate_unknown_settings() {
        assert_eq!(translate(COLOR, b"white / black"), symbol("terminal_dark"));
        assert_eq!(translate(AUTH, b"password"), symbol("ssh_only_password"));
        assert_eq!(translate(AUTH, b"publickey,password"), 0);
        assert_eq!(
            translate(AUTH, b"PublicKey, keyboard-interactive, Password"),
            symbol("ssh_prompts_auto")
        );
        assert_eq!(translate(FAMILY, b"ipv6"), symbol("ipv6"));
        assert_eq!(translate(COMPRESSION, b"other"), 0);
        assert_eq!(translate(HANDLED, b"Logon Script"), 0);
        assert_eq!(translate(PROTOCOL, &[0xff]), 0);
        assert_eq!(translate(AUTH, &[b'a'; 4097]), 0);
    }
}
