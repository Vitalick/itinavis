#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Sql, 2,
    requires: [Files],
    optional: [],
    schemes: [],
    commands: [],
    menu: [Sqlite],
}
