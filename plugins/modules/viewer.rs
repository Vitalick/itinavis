#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Viewer, 1,
    requires: [Files],
    optional: [Analysis],
    schemes: [],
    commands: [],
    menu: [View, Quick, Gallery],
}
