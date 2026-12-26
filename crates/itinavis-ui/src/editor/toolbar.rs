//! One command list drives both the toolbar and its overflow menu.
use super::*;
use gpui_kit::assets::IconName as Icon;
use gpui_kit::component::{input, menu::PopupMenuItem};
use itinavis_ui_components::DropdownMenu;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Preview,
    Edit,
    New,
    Open,
    Save,
    SaveAs,
    Undo,
    Redo,
    Wrap,
    Find,
    Replace,
    Original,
    Current,
    Close,
}

use Tool::*;

impl Tool {
    fn spec(self) -> (&'static str, Icon, Option<&'static str>) {
        match self {
            Preview => ("common.preview", Icon::Eye, None),
            Edit => ("common.edit", Icon::Pencil, None),
            New => ("editor.new", Icon::FilePlus, None),
            Open => ("common.open", Icon::FolderOpen, None),
            Save => ("editor.save", Icon::Save, Some("Ctrl+S")),
            SaveAs => ("editor.save_as", Icon::SaveAll, Some("Ctrl+Shift+S")),
            Undo => ("editor.undo", Icon::Undo2, Some("Ctrl+Z")),
            Redo => ("editor.redo", Icon::Redo2, Some("Ctrl+Y")),
            Wrap => ("editor.wrap", Icon::TextWrap, None),
            Find => ("common.find", Icon::Search, Some("Ctrl+F")),
            Replace => ("editor.search.replace", Icon::Replace, Some("Ctrl+R")),
            Original => ("editor.versions.base", Icon::FileDiff, None),
            Current => ("editor.versions.current", Icon::FileClock, None),
            Close => ("editor.close", Icon::X, None),
        }
    }

    fn group(self) -> u8 {
        match self {
            Preview | Edit => 0,
            New | Open | Save | SaveAs => 1,
            Undo | Redo | Wrap => 2,
            Find | Replace => 3,
            Original | Current => 4,
            Close => 5,
        }
    }

    fn checked(self, docs: &Documents, cx: &App) -> Option<bool> {
        let tab = &docs.tabs[docs.active];
        match self {
            Preview => Some(docs.preview.is_some()),
            Edit => Some(docs.preview.is_none()),
            Find => Some(docs.find_open(cx)),
            Replace => Some(
                tab.search
                    .as_ref()
                    .is_some_and(|s| s.bar.read(cx).replacing()),
            ),
            Wrap => Some(tab.wrap),
            Original | Current => Some(
                tab.compare
                    .as_ref()
                    .is_some_and(|(_, key)| key == self.spec().0),
            ),
            _ => None,
        }
    }

    fn disabled(self, docs: &Documents) -> bool {
        docs.busy
            || matches!(self, Save | SaveAs | Undo | Redo | Replace)
                && !docs.tabs[docs.active].writable()
    }

    fn hint(self, cx: &App) -> String {
        let (key, _, keys) = self.spec();
        let title = label(key);
        let keys = if self == Redo && cx.platform_info().is_mac() {
            Some("Ctrl+Shift+Z")
        } else {
            keys
        };
        match keys {
            Some(keys) => format!("{title} · {}", itinavis::shortcut(keys)),
            None => title,
        }
    }
}

// Widths in rem include the group gaps, mode and close buttons.
// Reserve the overflow button until the whole strip fits.
fn tools(width: f32, writable: bool, has_file: bool) -> (Vec<Tool>, Vec<Tool>) {
    let order = [
        New, Open, Save, SaveAs, Undo, Redo, Wrap, Find, Replace, Original, Current,
    ];
    order
        .into_iter()
        .filter(|&t| (writable || t != Replace) && (has_file || t != Current))
        .partition(|&t| {
            width
                >= match t {
                    Save => 10.,
                    Find => 12.,
                    Undo => 14.,
                    Redo => 17.,
                    New | Open => 22.,
                    SaveAs => 25.,
                    Wrap => 29.,
                    Replace => 34.,
                    Original | Current => 56.,
                    _ => unreachable!(),
                }
        })
}

impl Documents {
    fn perform(&mut self, tool: Tool, win: &mut Window, cx: &mut Context<Self>) {
        if tool.disabled(self) {
            return;
        }
        let tab = &mut self.tabs[self.active];
        match tool {
            Preview | Edit => {
                if (tool == Preview) != self.preview.is_some() {
                    self.toggle_mode(win, cx);
                }
            }
            New => {
                let draft = Document::draft(tab.doc.folder.clone());
                self.add(draft, win, cx);
            }
            Open => self.pick(win, cx),
            Save | SaveAs => self.save(tool == SaveAs, win, cx),
            Undo | Redo => {
                let focus = tab.input.focus_handle(cx);
                win.focus(&focus, cx);
                let action: Box<dyn Action> = match tool {
                    Undo => Box::new(input::Undo),
                    _ => Box::new(input::Redo),
                };
                win.dispatch_action(action, cx);
            }
            Wrap => {
                tab.wrap = !tab.wrap;
                for state in
                    std::iter::once(&tab.input).chain(tab.compare.as_ref().map(|(state, _)| state))
                {
                    state.update(cx, |s, cx| s.set_soft_wrap(tab.wrap, win, cx));
                }
                cx.notify();
            }
            Find | Replace => self.toggle_search(tool == Replace, win, cx),
            Original | Current => self.compare(tool == Current, win, cx),
            Close => {
                if self.close(false, win, cx) {
                    cx.emit(Closed);
                }
            }
        }
    }

    fn tool_button(&self, tool: Tool, width: f32, cx: &Context<Self>) -> Button {
        let (key, icon, _) = tool.spec();
        let checked = tool.checked(self, cx);
        let mode = matches!(tool, Preview | Edit);
        let show_label = (mode && width >= 44.)
            || matches!(tool, Original | Current)
            || (tool == Wrap && width >= 56.);
        let id = match tool {
            Preview => "editor.preview",
            Edit => "editor.edit",
            Find => "editor.find",
            Open => "editor.open",
            _ => key,
        };
        Button::new(id)
            .small()
            .compact()
            .ghost()
            .flex_shrink_0()
            .icon(icon)
            .when(show_label, |b| b.label(label(key)))
            .accessibility_label(label(key))
            .tooltip(tool.hint(cx))
            .disabled(tool.disabled(self))
            .when_some(checked, |b, on| b.selected(on).toggled(on))
            .on_click(cx.listener(move |docs, _, win, cx| docs.perform(tool, win, cx)))
    }

    pub(super) fn render_toolbar(
        &self,
        width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = &self.tabs[self.active];
        let mut row = div()
            .id("editor-toolbar")
            .test_support()
            .size_full()
            .flex()
            .gap_0p5()
            .items_center();
        if self.preview.is_some() || itinavis_plugins::enabled(itinavis_plugins::Plugin::Viewer) {
            row = row
                .child(self.tool_button(Preview, width, cx))
                .child(self.tool_button(Edit, width, cx));
        }
        if let Some(preview) = &self.preview {
            if preview.read(cx).can_find_text() {
                row = row.child(self.tool_button(Find, width, cx));
            }
        } else {
            let (visible, hidden) = tools(width, tab.writable(), tab.doc.file().is_some());
            let mut last = None;
            for tool in visible {
                if last.is_some_and(|group| group != tool.group()) {
                    row = row.child(div().w_px().h_4().mx_0p5().bg(cx.theme().border));
                }
                last = Some(tool.group());
                row = row.child(self.tool_button(tool, width, cx));
            }
            if !hidden.is_empty() {
                let owner = cx.weak_entity();
                let more = Button::new("editor.more")
                    .small()
                    .compact()
                    .ghost()
                    .icon(Icon::Ellipsis)
                    .when(width >= 38., |b| b.label(label("editor.more")))
                    .accessibility_label(label("editor.more"))
                    .tooltip(label("editor.more"))
                    .disabled(self.busy)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, cx| {
                        let Some(entity) = owner.upgrade() else {
                            return menu;
                        };
                        let docs = entity.read(cx);
                        let mut last = None;
                        for &tool in &hidden {
                            if last.is_some_and(|group| group != tool.group()) {
                                menu = menu.separator();
                            }
                            last = Some(tool.group());
                            let weak = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(tool.hint(cx))
                                    .icon(tool.spec().1)
                                    .when_some(tool.checked(docs, cx), |item, on| item.checked(on))
                                    .disabled(tool.disabled(docs))
                                    .on_click(move |_, win, cx| {
                                        let _ =
                                            weak.update(cx, |docs, cx| docs.perform(tool, win, cx));
                                    }),
                            );
                        }
                        menu.scrollable(true)
                    });
                row = row.child(more);
            }
        }
        row.child(div().flex_1())
            .child(self.tool_button(Close, width, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Tool::*, tools};

    #[test]
    fn overflow_partitions_the_same_commands_at_every_width() {
        for width in 9..=90 {
            for writable in [false, true] {
                for file in [false, true] {
                    let (shown, hidden) = tools(width as f32, writable, file);
                    let (all, _) = tools(100., writable, file);
                    assert_eq!(all.contains(&Replace), writable);
                    assert_eq!(all.contains(&Current), file);
                    for tool in all {
                        assert_ne!(shown.contains(&tool), hidden.contains(&tool));
                    }
                    if width >= 14 {
                        assert!([Save, Undo, Find].iter().all(|t| shown.contains(t)));
                    }
                    assert_eq!(hidden.is_empty(), width >= 56);
                }
            }
        }
    }
}
