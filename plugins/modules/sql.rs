#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Sql, 1,
    requires: [Files],
    optional: [],
    schemes: [],
    commands: [],
    menu: [Sqlite],
}
