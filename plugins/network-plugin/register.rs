#[path = "../../sdk/native/plugin.rs"]
#[macro_use]
pub mod sdk;

register! {
    Network, 1,
    metadata: include_bytes!("metadata.json"),
    requires: [],
    optional: [],
    schemes: [],
    commands: [],
    menu: [],
}
