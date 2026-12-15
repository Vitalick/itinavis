#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Compat, 1,
    metadata: include_bytes!("metadata.json"),
    requires: [Files],
    optional: [Viewer],
    schemes: [],
    commands: [],
    menu: [],
}
