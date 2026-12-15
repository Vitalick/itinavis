#[path = "../../sdk/native/plugin.rs"]
#[macro_use]
pub mod sdk;

register! {
    WebDav, 1,
    metadata: include_bytes!("metadata.json"),
    requires: [Files],
    optional: [],
    schemes: ["webdav+http", "webdav+https"],
    commands: [],
    menu: [],
}
