#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Sql, 2,
    metadata: include_bytes!("metadata.json"),
    requires: [Files],
    optional: [],
    schemes: [],
    commands: [],
    menu: [Sqlite],
}
