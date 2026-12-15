//! A two-level virtual filesystem with no access to the host's files.
use itinavis_plugin_sdk::{Value, json, run};
use std::io;

const WELCOME: &[u8] = b"Welcome to an Itinavis filesystem extension.\n";
const SAMPLE: &[u8] = &[0, 1, 2, 255];

fn respond(request: Value) -> io::Result<Vec<u8>> {
    if request.get("archive").is_some() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let listing = match (request["op"].as_str(), request["path"].as_str()) {
        (Some("list"), Some("/")) => json!([
            {"name":"Welcome.txt","kind":"file","size":WELCOME.len()},
            {"name":"Examples","kind":"folder"}
        ]),
        (Some("list"), Some("/Examples")) => json!([
            {"name":"bytes.bin","kind":"file","size":SAMPLE.len()}
        ]),
        (Some("read"), Some("/Welcome.txt")) => return Ok(WELCOME.to_vec()),
        (Some("read"), Some("/Examples/bytes.bin")) => return Ok(SAMPLE.to_vec()),
        _ => return Err(io::ErrorKind::NotFound.into()),
    };
    Ok(listing.to_string().into_bytes())
}

fn main() -> io::Result<()> {
    run(respond)
}

#[test]
fn binary_contents_match_the_listing_and_unknown_paths_fail() {
    let list = respond(json!({"op":"list","path":"/Examples"})).unwrap();
    let rows = String::from_utf8(list).unwrap().parse::<Value>().unwrap();
    let data = respond(json!({"op":"read","path":"/Examples/bytes.bin"})).unwrap();
    assert_eq!(rows[0]["size"], json!(data.len()));
    assert_eq!(data, SAMPLE);
    assert!(respond(json!({"op":"read","path":"/../secret"})).is_err());
    assert!(respond(json!({"op":"delete","path":"/Welcome.txt"})).is_err());
}
