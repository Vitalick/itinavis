#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Search, 1,
    requires: [Files],
    optional: [],
    schemes: [],
    commands: ["search"],
    menu: [Search],
}
