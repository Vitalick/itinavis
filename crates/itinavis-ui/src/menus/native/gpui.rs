use super::*;

pub(super) struct Items;

impl MenuItems for Items {
    fn collect(_: &App, _: bool) -> Self {
        Self
    }

    fn update(&self, _: &Workspace, _: &Window, _: bool, _: &App) {}
}
