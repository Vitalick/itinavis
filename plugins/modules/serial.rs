#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Serial, 1,
    requires: [Terminal],
    optional: [],
    schemes: [],
    commands: [],
    menu: [Stream],
}
