#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Analysis, 2,
    requires: [Files],
    optional: [],
    schemes: [],
    commands: ["analyze"],
    menu: [Map, Details],
}
