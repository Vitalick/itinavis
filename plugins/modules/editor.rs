#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Editor, 1,
    requires: [Files],
    optional: [],
    schemes: [],
    commands: [],
    menu: [Edit, NewFile],
}
