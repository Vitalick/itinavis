#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Raw, 1,
    requires: [Terminal],
    optional: [],
    schemes: ["tcp"],
    commands: [],
    menu: [Stream],
}
