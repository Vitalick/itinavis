#[path = "../../sdk/native/plugin.rs"]
#[macro_use]
pub mod sdk;

register! {
    WebDav, 1,
    requires: [Files],
    optional: [],
    schemes: ["webdav+http", "webdav+https"],
    commands: [],
    menu: [],
}
