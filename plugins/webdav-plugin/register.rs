#[path = "../../sdk/native/plugin.rs"]
#[macro_use]
pub mod sdk;

register! {
    WebDav, 2,
    metadata: include_bytes!("metadata.json"),
    requires: [Files, Network],
    optional: [],
    schemes: ["webdav+http", "webdav+https"],
    commands: [],
    menu: [],
}
