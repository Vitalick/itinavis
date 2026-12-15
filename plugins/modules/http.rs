#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Http, 1,
    requires: [Files],
    optional: [],
    schemes: ["http", "https"],
    commands: [],
    menu: [],
}
