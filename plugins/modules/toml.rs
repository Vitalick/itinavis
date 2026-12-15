#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Toml, 1,
    requires: [Viewer],
    optional: [],
    schemes: [],
    commands: [],
    menu: [],
}
