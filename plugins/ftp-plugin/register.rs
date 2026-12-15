#[path = "../../sdk/native/ftp.rs"]
pub(crate) mod abi;
#[path = "../../sdk/native/plugin.rs"]
#[macro_use]
pub mod sdk;

register! {
    Ftp, 2,
    metadata: include_bytes!("metadata.json"),
    requires: [Files],
    optional: [],
    schemes: ["ftp", "ftps", "ftpsi"],
    commands: [],
    menu: [],
    handler: handler,
    bytes: bytes,
}

fn handler(op: u32, key: u64) -> u64 {
    if op != abi::REPLY_CLASS {
        return 0;
    }
    match key {
        500 | 501 | 502 | 504 | 522 => abi::UNSUPPORTED,
        332 | 530 | 532 | 550 => abi::DENIED,
        421 | 425 | 426 => abi::ABORTED,
        _ => 0,
    }
}

fn bytes(op: u32, input: &[u8]) -> u64 {
    let Ok(line) = std::str::from_utf8(input) else {
        return 0;
    };
    passive_port(op, line).map_or(0, u64::from)
}

fn decimal<T: std::str::FromStr>(field: &str) -> Option<T> {
    if !field.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

fn passive_port(op: u32, line: &str) -> Option<u16> {
    let value = line.split_once('(')?.1.split_once(')')?.0;
    match op {
        abi::EPSV_PORT => {
            let delimiter = value.chars().next().filter(char::is_ascii_graphic)?;
            let mut fields = value.split(delimiter);
            for _ in 0..3 {
                if !fields.next()?.is_empty() {
                    return None;
                }
            }
            let port = decimal(fields.next()?)?;
            if !fields.next()?.is_empty() || fields.next().is_some() {
                return None;
            }
            Some(port)
        }
        abi::PASV_PORT => {
            let mut fields = value.split(',');
            let mut octets = [0_u8; 6];
            for octet in &mut octets {
                *octet = decimal(fields.next()?.trim())?;
            }
            if fields.next().is_some() {
                return None;
            }
            Some(u16::from_be_bytes([octets[4], octets[5]]))
        }
        _ => None,
    }
}
