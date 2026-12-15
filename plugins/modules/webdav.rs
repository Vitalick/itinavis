#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    WebDav, 1,
    requires: [Files],
    optional: [],
    schemes: ["webdav+http", "webdav+https"],
    commands: [],
    menu: [],
}
