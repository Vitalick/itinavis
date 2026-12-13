use super::*;
use gpui_kit::component::menu::DropdownMenu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bar {
    Top,
    Side,
    Bottom,
}

impl Bar {
    pub(super) fn caption(self, title: &str) -> &str {
        if self == Self::Bottom {
            title
                .strip_suffix('…')
                .or_else(|| title.strip_suffix("..."))
                .unwrap_or(title)
                .trim_end()
        } else {
            title
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Launcher {
    pub name: String,
    pub command: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Bars {
    pub top: bool,
    pub vertical: bool,
    pub commands: Vec<Launcher>,
    top_items: Vec<Item>,
    side_items: Vec<Item>,
    bottom_items: Vec<Item>,
}

impl Default for Bars {
    fn default() -> Self {
        use Item::*;
        Self {
            top: true,
            vertical: false,
            commands: Vec::new(),
            top_items: vec![
                Columns, Rows, Close, Quick, Servers, Search, Language, Theme, Settings, Transfers,
            ],
            side_items: vec![Swap, Copy, Move, Create, Delete],
            bottom_items: vec![Rename, View, Edit, Copy, Move, Create, Delete],
        }
    }
}

impl Bars {
    pub(crate) fn entries(&self, which: Bar) -> &[Item] {
        match which {
            Bar::Top => &self.top_items,
            Bar::Side => &self.side_items,
            Bar::Bottom => &self.bottom_items,
        }
    }
    pub(crate) fn edit(&mut self, which: Bar, item: Item, step: Option<isize>) {
        let entries = match which {
            Bar::Top => &mut self.top_items,
            Bar::Side => &mut self.side_items,
            Bar::Bottom => &mut self.bottom_items,
        };
        if let Some(ix) = entries.iter().position(|v| *v == item) {
            if let Some(step) = step {
                let to = ix.saturating_add_signed(step).min(entries.len() - 1);
                entries.swap(ix, to);
            } else {
                entries.remove(ix);
            }
        } else if step.is_none() {
            entries.push(item);
        }
    }
}

impl Workspace {
    pub(crate) fn divider_toolbar(&self) -> bool {
        self.settings.bars.vertical
            && !self.solo
            && matches!(
                self.layout,
                Layout::Split {
                    axis: SplitAxis::Columns,
                    ..
                }
            )
    }

    fn direction(&self, cx: &App) -> Option<&'static str> {
        self.destination(cx)?;
        let (_, axis, follows) = self.layout.neighbor_position(self.group(self.active))?;
        Some(match (axis, follows) {
            (SplitAxis::Columns, true) => "→",
            (SplitAxis::Columns, false) => "←",
            (SplitAxis::Rows, true) => "↓",
            (SplitAxis::Rows, false) => "↑",
        })
    }

    fn tool(&self, bar: Bar, item: Item, narrow: bool, cx: &Context<Self>) -> AnyElement {
        use Item::*;
        if item == Transfers && bar == Bar::Top {
            return self.operations_button(cx).into_any_element();
        }
        let key = item.shortcut(self.settings.legacy_pane_keys);
        let title = label(item.label());
        let title = bar.caption(&title);
        let id = match (bar, item) {
            (Bar::Top, Settings) => "preferences",
            (Bar::Top, Servers) => "ssh",
            (Bar::Top, Quick) => "quick-preview",
            (Bar::Top, Theme) => "theme",
            _ => item.label(),
        };
        let reason = self.reason(item, cx);
        let mut tip = title.to_owned();
        if !key.is_empty() {
            tip.push_str(&format!("  {key}"));
        }
        if let Some(reason) = reason {
            tip.push_str(&format!(" · {}", label(reason)));
        }
        if item == Language && bar != Bar::Bottom {
            let owner = cx.weak_entity();
            let current = self.settings.language;
            return Button::new(id)
                .ghost()
                .small()
                .compact()
                .icon(IconName::Globe)
                .accessibility_label(title.to_owned())
                .tooltip(tip)
                .when(bar == Bar::Top, |b| b.label(current.to_uppercase()))
                .dropdown_menu(move |mut menu, _, _| {
                    for (code, name) in [("ru", "Русский"), ("en", "English")] {
                        let owner = owner.clone();
                        menu =
                            menu.item(PopupMenuItem::new(name).checked(code == current).on_click(
                                move |_, _, cx| {
                                    let _ = owner.update(cx, |w, cx| {
                                        w.settings.language = code;
                                        gpui_kit::component::set_locale(code);
                                        w.save_settings(cx);
                                        cx.refresh_windows();
                                    });
                                },
                            ));
                    }
                    menu
                })
                .into_any_element();
        }
        let mut button = Button::new(id)
            .when(bar != Bar::Bottom, |b| b.ghost())
            .small()
            .compact()
            .accessibility_label(title.to_owned())
            .tooltip(tip)
            .disabled(reason.is_some())
            .selected(self.checked(item, cx))
            .on_click(cx.listener(move |w, _, win, cx| w.perform(item, win, cx)));
        if bar == Bar::Bottom {
            button = button
                .w_full()
                .h_8()
                .when(reason.is_some(), |b| {
                    b.text_color(cx.theme().muted_foreground)
                })
                .when(!key.is_empty(), |b| {
                    b.child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(key),
                    )
                })
                .when(!narrow || key.is_empty(), |b| {
                    b.child(div().min_w_0().truncate().child(title.to_owned()))
                });
        } else {
            button = match item {
                Columns => button
                    .icon(IconName::PanelLeft)
                    .when(!narrow && bar == Bar::Top, |b| b.label(label("split"))),
                Rows => button.icon(IconName::PanelBottom),
                Close | CloseTab => button.icon(IconName::Close),
                View | Quick => button
                    .icon(IconName::Eye)
                    .when(!narrow && bar == Bar::Top, |b| b.label(label("preview"))),
                Theme => button.icon(if cx.theme().is_dark() {
                    IconName::Moon
                } else {
                    IconName::Sun
                }),
                Settings => button.icon(assets::IconName::Settings),
                Servers => button
                    .icon(assets::IconName::Network)
                    .when(!narrow && bar == Bar::Top, |b| {
                        b.label(label("ssh_servers"))
                    }),
                Search => button.icon(IconName::Search),
                Refresh => button.icon(IconName::RefreshCw),
                Focus => button.icon(assets::IconName::SquareTerminal),
                New => button.icon(assets::IconName::Plus),
                Copy => button.icon(assets::IconName::Copy),
                Swap => button.icon(assets::IconName::ArrowLeftRight),
                Move => button.icon(assets::IconName::Move),
                Create => button.icon(assets::IconName::FolderPlus),
                Delete => button.icon(assets::IconName::Trash),
                Drive => button.icon(assets::IconName::HardDrive),
                _ if bar == Bar::Side => button.label(title.chars().take(2).collect::<String>()),
                _ => button.label(title.to_owned()),
            };
        }
        if bar == Bar::Side
            && matches!(item, Copy | Move)
            && let Some(direction) = self.direction(cx)
        {
            button = button.xsmall().label(direction);
        }
        button.into_any_element()
    }

    pub(crate) fn toolbar(&self, bar: Bar, window: &Window, cx: &Context<Self>) -> AnyElement {
        let side = bar == Bar::Side;
        let items = self.settings.bars.entries(bar);
        // A customized bar can run out of space even in a wide window.
        // Keep the command name in the tooltip and accessible label.
        let narrow = if bar == Bar::Bottom {
            window.viewport_size().width < window.rem_size() * (9. * items.len() as f32 + 0.5)
        } else {
            window.viewport_size().width < window.rem_size() * 55.
        };
        let id = match bar {
            Bar::Top => "toolbar",
            Bar::Side => "side-tools",
            Bar::Bottom => "function-keys",
        };
        div()
            .id(id)
            .test_support()
            .role(Role::Toolbar)
            .flex()
            .items_center()
            .flex_shrink_0()
            .border_color(cx.theme().border)
            .when(side, |d| {
                d.flex_col()
                    .w_10()
                    .gap_1()
                    .py_2()
                    .border_r_1()
                    .overflow_y_scroll()
            })
            .when(!side, |d| d.px_2().overflow_x_scroll())
            .when(bar == Bar::Top, |d| {
                d.h_9().gap_1().border_b_1().bg(cx.theme().list_head)
            })
            .when(bar == Bar::Bottom, |d| {
                d.py_2().gap_2().border_t_1().bg(cx.theme().sidebar)
            })
            .children(items.iter().map(|&item| {
                div()
                    .when(bar == Bar::Bottom, |d| d.flex_1().min_w(rems(2.5)))
                    .when(bar != Bar::Bottom, |d| d.flex_shrink_0())
                    .when(item == Item::Language && bar == Bar::Top, |d| d.ml_auto())
                    .child(self.tool(bar, item, narrow, cx))
            }))
            .into_any_element()
    }
}
