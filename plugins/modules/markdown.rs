#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Markdown, 1,
    requires: [Viewer],
    optional: [],
    schemes: [],
    commands: [],
    menu: [],
}
