#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Transfers, 1,
    requires: [Files],
    optional: [],
    schemes: [],
    commands: ["copy", "move", "compare", "sync", "run"],
    menu: [Copy, CopyTo, Move, MoveTo, Delete, Synchronize, Transfers],
}
