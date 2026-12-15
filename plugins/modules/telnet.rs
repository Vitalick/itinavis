#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Telnet, 1,
    requires: [Terminal],
    optional: [],
    schemes: ["telnet"],
    commands: [],
    menu: [Stream],
}
