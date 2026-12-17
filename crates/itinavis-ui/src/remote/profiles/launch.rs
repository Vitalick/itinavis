use super::*;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use itinavis_ui_components::ButtonGroup;

const MODES: [Mode; 3] = [Mode::Terminal, Mode::Files, Mode::Both];

impl Mode {
    pub(super) fn list_label(self) -> String {
        label(match self {
            Self::Terminal => "server.connection.list_ssh",
            Self::Files => "server.connection.list_sftp",
            Self::Both => "server.connection.list_both",
        })
    }

    pub(super) fn short_label(self) -> String {
        match self {
            Self::Terminal => "SSH".into(),
            Self::Files => "SFTP".into(),
            Self::Both => label("server.pair"),
        }
    }

    fn row_id(self) -> &'static str {
        match self {
            Self::Terminal => "server-ssh",
            Self::Files => "server-files",
            Self::Both => "server-both",
        }
    }
}

fn choices(defaults: bool, global: Mode) -> impl Iterator<Item = (Option<Mode>, String)> {
    (!defaults)
        .then(|| {
            (
                None,
                format!("{} ({})", label("server.inherit"), global.short_label()),
            )
        })
        .into_iter()
        .chain(
            MODES
                .into_iter()
                .filter(|mode| SshChannels::current().resolve(Some(*mode)) == Some(*mode))
                .map(|mode| (Some(mode), mode.list_label())),
        )
}

impl Manager {
    pub(super) fn launch_buttons(
        &self,
        profile: &Profile,
        primary: Mode,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = profile.id;
        let storage = profile.storage.is_some();
        let button = |mode: Mode| {
            self.connect_button((mode.row_id(), id as usize), Some(id), mode, storage, cx)
        };
        if storage {
            return button(Mode::Files).into_any_element();
        }
        let channels = SshChannels::current();
        if !channels.both() {
            return channels.resolve(None).map_or_else(
                || div().into_any_element(),
                |mode| button(mode).into_any_element(),
            );
        }
        ButtonGroup::new(("server-launch", id as usize))
            .flex_shrink_0()
            .children(
                MODES
                    .into_iter()
                    .filter(|mode| *mode != primary)
                    .map(|mode| button(mode).w(rems(3.2))),
            )
            .into_any_element()
    }

    pub(super) fn launch_picker(&self, cx: &Context<Self>) -> AnyElement {
        let defaults = self.page == Page::Defaults;
        let global = self
            .store
            .read(cx)
            .data
            .defaults
            .double_click
            .unwrap_or_default();
        let selected = if defaults {
            Some(self.double_click.unwrap_or_default())
        } else {
            self.double_click
        };
        ButtonGroup::new("server-launch-choice")
            .small()
            .disabled(self.store.read(cx).busy)
            .children(choices(defaults, global).map(|(choice, title)| {
                let key = choice.map_or("inherit", Mode::row_id);
                Button::new(SharedString::from(format!("launch-{key}")))
                    .label(choice.map_or_else(|| title.clone(), Mode::short_label))
                    .tooltip(title.clone())
                    .accessibility_label(title)
                    .selected(choice == selected)
                    .on_click(cx.listener(move |m, _, _, cx| {
                        m.double_click = choice;
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    pub(super) fn launch_menu(
        menu: PopupMenu,
        owner: &WeakEntity<Self>,
        profile: Option<u64>,
        win: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let owner = owner.clone();
        menu.submenu(
            label("server.connection.double_click"),
            win,
            cx,
            move |mut sub, _, cx| {
                let Some(manager) = owner.upgrade() else {
                    return sub;
                };
                let store = manager.read(cx).store.read(cx);
                if store.busy || store.path.is_none() {
                    return sub;
                }
                let global = SshChannels::current()
                    .resolve(store.data.defaults.double_click)
                    .unwrap_or_default();
                let selected = match profile {
                    None => Some(global),
                    Some(id) => store.data.profile(id).and_then(|p| p.prefs.double_click),
                };
                for (choice, title) in choices(profile.is_none(), global) {
                    let owner = owner.clone();
                    sub = sub.item(
                        PopupMenuItem::new(title)
                            .checked(choice == selected)
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |m, cx| {
                                    let mut next = m.store.read(cx).data.clone();
                                    let prefs = if let Some(id) = profile {
                                        let Some(p) = next.profiles.iter_mut().find(|p| p.id == id)
                                        else {
                                            return;
                                        };
                                        &mut p.prefs
                                    } else {
                                        &mut next.defaults
                                    };
                                    if prefs.double_click != choice {
                                        prefs.double_click = choice;
                                        m.persist(next, None, win, cx);
                                    }
                                });
                            }),
                    );
                }
                sub
            },
        )
    }
}
