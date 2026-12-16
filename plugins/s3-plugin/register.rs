#[path = "../../sdk/native/s3.rs"]
mod abi;
#[path = "../../sdk/native/plugin.rs"]
#[macro_use]
pub mod sdk;

register! {
    S3, 3,
    metadata: include_bytes!("metadata.json"),
    requires: [Files, Network],
    optional: [],
    schemes: ["s3"],
    commands: [],
    menu: [Versions],
    handler: handler,
    bytes: bytes,
}

fn handler(op: u32, key: u64) -> u64 {
    match op {
        abi::QUERY_CHARS | abi::KEY_CHARS if key < 2 => {
            let mut mask = 0;
            for bit in 0..64 {
                let byte = (key * 64 + bit) as u8;
                if byte.is_ascii_alphanumeric()
                    || b"-_.~".contains(&byte)
                    || (op == abi::KEY_CHARS && byte == b'/')
                {
                    mask |= 1_u64 << bit;
                }
            }
            mask
        }
        abi::STATUS | abi::RANGE_STATUS | abi::DELETE_STATUS => status(op, key),
        _ => 0,
    }
}

fn status(op: u32, code: u64) -> u64 {
    match code {
        200 if op != abi::RANGE_STATUS => abi::SUCCESS,
        206 if op == abi::RANGE_STATUS => abi::SUCCESS,
        204 if op == abi::DELETE_STATUS => abi::SUCCESS,
        300..=399 => abi::WRONG_REGION,
        401 | 403 => abi::DENIED,
        404 => abi::MISSING,
        405 | 501 => abi::UNSUPPORTED,
        409 | 412 => abi::PRECONDITION,
        408 | 504 => abi::TIMEOUT,
        416 => abi::RANGE,
        429 | 503 => abi::BUSY,
        _ => 0,
    }
}

fn bytes(op: u32, value: &[u8]) -> u64 {
    match op {
        abi::REGION | abi::BUCKET => abi::standard_addressing(op, value),
        abi::XML_ERROR => {
            let xml = String::from_utf8_lossy(value);
            if xml.contains("<Code>ExpiredToken</Code>") {
                abi::EXPIRED_TOKEN
            } else if xml.contains("<Code>SignatureDoesNotMatch</Code>") {
                abi::SIGNATURE
            } else if xml.contains("<Code>AuthorizationHeaderMalformed</Code>") {
                abi::WRONG_REGION
            } else {
                0
            }
        }
        _ => 0,
    }
}
