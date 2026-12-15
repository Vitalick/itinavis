#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Http, 1,
    metadata: include_bytes!("metadata.json"),
    requires: [Files, WebDav],
    optional: [],
    schemes: ["http", "https"],
    commands: [],
    menu: [],
}
