#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Analysis, 2,
    metadata: include_bytes!("metadata.json"),
    requires: [Files],
    optional: [],
    schemes: [],
    commands: ["analyze"],
    menu: [Map, Details],
}
