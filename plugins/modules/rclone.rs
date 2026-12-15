#[path = "../../sdk/native/plugin.rs"]
pub mod sdk;

register! {
    Rclone, 1,
    requires: [Files],
    optional: [],
    schemes: ["rclone"],
    commands: [],
    menu: [],
}
