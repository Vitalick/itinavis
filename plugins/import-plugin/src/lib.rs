//! Read-only settings import. Each format has a separate bounded decoder.
pub mod ini;
pub use ini::itinavis_ini_v1;
#[path = "../register.rs"]
mod policy;
pub use policy::{format, sdk};
#[path = "../../../sdk/native/import_wire.rs"]
mod wire;
mod xml;

use format::{INVALID_XML, RESULT_LIMIT, ResultSink, SUCCESS, XML_LIMIT};
use std::{ffi::c_void, io};
use zeroize::Zeroizing;

struct Reply(Zeroizing<Vec<u8>>);

impl io::Write for Reply {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > RESULT_LIMIT - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn decode(bytes: &[u8], include_commands: bool) -> Result<Reply, u32> {
    let mut decoded = Zeroizing::new(String::new());
    let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let decode = if bytes[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let (units, tail) = bytes[2..].as_chunks::<2>();
        if !tail.is_empty() {
            return Err(INVALID_XML);
        }
        for ch in char::decode_utf16(units.iter().copied().map(decode)) {
            decoded.push(ch.map_err(|_| INVALID_XML)?);
        }
        decoded.as_str()
    } else {
        std::str::from_utf8(bytes).map_err(|_| INVALID_XML)?
    };
    let model = xml::parse(text.trim_start_matches('\u{feff}'), include_commands)?;
    let mut output = Reply(Zeroizing::new(Vec::new()));
    serde_json::to_writer(&mut output, &model).map_err(|_| INVALID_XML)?;
    Ok(output)
}

/// Parse a user-selected export, returning only eligible session options.
///
/// # Safety
/// The caller must keep the immutable input and the sink context valid until
/// return. The sink must consume its borrowed result synchronously and may
/// neither retain the result pointer nor unwind through the C boundary.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_import_xml_v1(
    bytes: *const u8,
    len: usize,
    ctx: *mut c_void,
    sink: ResultSink,
) -> u32 {
    // SAFETY: the two XML entry points have the same buffer and sink contract.
    unsafe { read_xml(bytes, len, ctx, sink, false) }
}

/// Read session options and saved command text, including command-only exports.
///
/// # Safety
/// The immutable input and exclusive sink context must be valid until return.
/// The sink may neither retain the response pointer nor unwind through the ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_import_xml_v2(
    bytes: *const u8,
    len: usize,
    ctx: *mut c_void,
    sink: ResultSink,
) -> u32 {
    // SAFETY: the two XML entry points have the same buffer and sink contract.
    unsafe { read_xml(bytes, len, ctx, sink, true) }
}

unsafe fn read_xml(
    bytes: *const u8,
    len: usize,
    ctx: *mut c_void,
    sink: ResultSink,
    include_commands: bool,
) -> u32 {
    if bytes.is_null() || ctx.is_null() || len == 0 || len > XML_LIMIT {
        return INVALID_XML;
    }
    // SAFETY: the caller keeps the input live for this call and its length is bounded.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
    let reply = match std::panic::catch_unwind(|| decode(bytes, include_commands)) {
        Ok(Ok(reply)) => reply,
        Ok(Err(code)) => return code,
        Err(_) => return INVALID_XML,
    };
    // SAFETY: the context is supplied by the caller and the reply is alive until return.
    let status = unsafe { sink(ctx, reply.0.as_ptr(), reply.0.len()) };
    if status == SUCCESS {
        SUCCESS
    } else {
        INVALID_XML
    }
}

#[cfg(test)]
mod tests;
