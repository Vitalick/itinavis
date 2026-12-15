#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Analysis, 1,
    requires: [Files],
    optional: [],
    schemes: [],
    commands: ["analyze"],
    menu: [Map, Details],
}
