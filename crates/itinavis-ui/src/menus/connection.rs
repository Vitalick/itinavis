//! Both launchers use the same commands as the Network menu.
use super::*;
use gpui_kit::component::menu::ContextMenuExt;
use itinavis_ui_components::DropdownMenu;

impl Item {
    pub(crate) fn connection_shortcut(key: &Keystroke) -> Option<Self> {
        let modifiers = key.modifiers;
        if !modifiers.alt
            || modifiers.control
            || modifiers.platform
            || !key.key.eq_ignore_ascii_case("q")
        {
            return None;
        }
        let item = if modifiers.shift {
            Self::Connect
        } else {
            Self::EnterHost
        };
        item.available().then_some(item)
    }

    pub(crate) fn connection_menu_item(self) -> PopupMenuItem {
        itinavis_files_ui::menu_item(label(self.label()), self.default_key(), None)
            .icon(bars::toolbar_icon(self))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ConnectionButton {
    Window,
    Sidebar,
    ServerDialog,
}

impl ConnectionButton {
    pub(crate) fn open(
        self,
        owner: &WeakEntity<Workspace>,
        item: Item,
        win: &mut Window,
        cx: &mut App,
    ) {
        // The server dialog can be open with only a storage provider such as FTP.
        if !item.available() {
            return;
        }
        if matches!(self, Self::ServerDialog) {
            win.close_dialog(cx);
        }
        let owner = owner.clone();
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| w.perform(item, win, cx));
        });
    }

    fn choices(self, mut menu: PopupMenu, owner: &WeakEntity<Workspace>) -> PopupMenu {
        for item in [Item::EnterHost, Item::Connect] {
            let owner = owner.clone();
            menu = menu.item(
                item.connection_menu_item()
                    .on_click(move |_, win, cx| self.open(&owner, item, win, cx)),
            );
        }
        menu
    }

    pub(crate) fn render(self, owner: WeakEntity<Workspace>, cx: &App) -> impl IntoElement {
        let in_title = matches!(self, Self::Window);
        let (primary, options) = if in_title {
            ("quick-connect", "quick-connect-options")
        } else {
            ("server-quick", "server-quick-options")
        };
        let trigger = |id| {
            Button::new(id).ghost().xsmall().when(in_title, |b| {
                let (ink, hover, pressed) = menu_button_colors(cx.theme());
                b.small().custom(
                    ButtonCustomVariant::new(cx)
                        .foreground(ink)
                        .hover(hover)
                        .active(pressed),
                )
            })
        };
        let main = owner.clone();
        let dropdown = owner.clone();
        let title = label(Item::EnterHost.label());
        let choices = format!("{} · {}", title, label(Item::Connect.label()));
        div()
            .id(("connection-options", self as usize))
            // Keep both buttons out of the title bar's native drag area.
            .when(in_title, |row| row.occlude())
            .flex()
            .flex_none()
            .items_center()
            .child(
                trigger(primary)
                    .icon(assets::IconName::Zap)
                    .accessibility_label(title.clone())
                    .tooltip(format!(
                        "{title}  {}",
                        itinavis::shortcut(Item::EnterHost.default_key())
                    ))
                    .on_click(move |_, win, cx| self.open(&main, Item::EnterHost, win, cx)),
            )
            .child(
                trigger(options)
                    .px_0()
                    .w_4()
                    .icon(assets::IconName::ChevronDown)
                    .accessibility_label(choices.clone())
                    .tooltip(choices)
                    .dropdown_menu_with_anchor(
                        if in_title {
                            Anchor::TopRight
                        } else {
                            Anchor::TopLeft
                        },
                        move |menu, _, _| self.choices(menu, &dropdown),
                    ),
            )
            .context_menu(move |menu, _, _| self.choices(menu, &owner))
    }
}
