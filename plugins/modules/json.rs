#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Json, 1,
    requires: [Viewer],
    optional: [],
    schemes: [],
    commands: [],
    menu: [],
}
