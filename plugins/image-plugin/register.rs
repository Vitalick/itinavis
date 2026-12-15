#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Image, 1,
    metadata: include_bytes!("metadata.json"),
    requires: [Viewer],
    optional: [],
    schemes: [],
    commands: [],
    menu: [],
}
