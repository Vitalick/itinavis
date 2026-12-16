#[macro_use]
#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;
register! {
    Ini, 1,
    metadata: include_bytes!("metadata.json"),
    requires: [],
    optional: [],
    schemes: [],
    commands: [],
    menu: [Import, Undo],
}
