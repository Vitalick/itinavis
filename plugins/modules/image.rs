#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Image, 1,
    requires: [Viewer],
    optional: [],
    schemes: [],
    commands: [],
    menu: [],
}
