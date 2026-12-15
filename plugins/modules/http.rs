#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Http, 1,
    requires: [Files, WebDav],
    optional: [],
    schemes: ["http", "https"],
    commands: [],
    menu: [],
}
