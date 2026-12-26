//! GPUI installs the native menus and handles action dispatch. Keep AppKit's
//! enabled states and checkmarks in sync without replacing the main menu.
use super::{NativeCommand, Workspace};
use crate::menus::Item;
use gpui_kit::{App, Keystroke, OperatingSystem, OwnedMenu, OwnedMenuItem, Window};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSDownArrowFunctionKey, NSEventModifierFlags as Flags, NSF1FunctionKey, NSMenu,
    NSMenuItem,
};
use objc2_foundation::NSString;
use std::cell::Cell;

struct Entry {
    item: Retained<NSMenuItem>,
    command: NativeCommand,
    key: Option<Retained<NSString>>,
    state: Cell<Option<(bool, bool, bool)>>,
}

#[derive(Default)]
pub(super) struct Items(Vec<Entry>);

impl super::MenuItems for Items {
    fn collect(cx: &App, legacy: bool) -> Self {
        let mut items = Self::default();
        let Some(main) = MainThreadMarker::new()
            .and_then(|mtm| NSApplication::sharedApplication(mtm).mainMenu())
        else {
            return items;
        };
        for (i, model) in cx.get_menus().unwrap_or_default().iter().enumerate() {
            if let Some(menu) = main.itemAtIndex(i as isize).and_then(|item| item.submenu()) {
                items.collect_menu(&menu, model, legacy);
            }
        }
        items
    }

    fn update(&self, w: &Workspace, win: &Window, dialog: bool, cx: &App) {
        // Don't let Cocoa intercept the editor's shortcuts or terminal input.
        let files = w.focus.is_focused(win) && !dialog;
        for entry in &self.0 {
            let enabled = !dialog && entry.command.enabled(w, cx);
            let checked = entry.command.checked(w, cx);
            let state = Some((enabled, checked, files));
            let old = entry.state.replace(state);
            if old == state {
                continue;
            }
            entry.item.setEnabled(enabled);
            entry.item.setState(isize::from(checked));
            if let Some(key) = &entry.key
                && old.is_none_or(|(_, _, shown)| shown != files)
            {
                if files {
                    entry.item.setKeyEquivalent(key);
                } else {
                    entry.item.setKeyEquivalent(&NSString::new());
                }
            }
        }
    }
}

impl Items {
    fn collect_menu(&mut self, menu: &NSMenu, model: &OwnedMenu, legacy: bool) {
        // GPUI's default validation only checks for the action handler.
        // Each command also has its own file, pane and session requirements.
        menu.setAutoenablesItems(false);
        for (index, row) in model.items.iter().enumerate() {
            let Some(item) = menu.itemAtIndex(index as isize) else {
                continue;
            };
            match row {
                OwnedMenuItem::Submenu(sub) => {
                    if let Some(menu) = item.submenu() {
                        self.collect_menu(&menu, sub, legacy);
                    }
                }
                OwnedMenuItem::Action { action, .. } => {
                    let Some(command) = action.as_any().downcast_ref::<NativeCommand>() else {
                        continue;
                    };
                    let key = if let NativeCommand::Builtin(cmd) = command {
                        // Cmd+F must reach the visible text preview even while
                        // the file list still owns keyboard focus after F3.
                        let shortcut = match cmd {
                            Item::FindText => "Ctrl+F",
                            Item::Search => "Alt+F7",
                            _ => cmd.shortcut(legacy),
                        };
                        equivalent(shortcut).map(|(key, flags)| {
                            item.setKeyEquivalentModifierMask(flags);
                            NSString::from_str(&key)
                        })
                    } else {
                        None
                    };
                    self.0.push(Entry {
                        item,
                        command: command.clone(),
                        key,
                        state: Cell::new(None),
                    });
                }
                _ => {}
            }
        }
    }
}

fn equivalent(shortcut: &str) -> Option<(String, Flags)> {
    let binding = shortcut.to_ascii_lowercase().replace('+', "-");
    let stroke =
        Keystroke::parse_with_os(&itinavis::mac_binding(&binding), OperatingSystem::Mac).ok()?;
    let mut flags = Flags::empty();
    if stroke.modifiers.platform {
        flags |= Flags::Command;
    }
    if stroke.modifiers.alt {
        flags |= Flags::Option;
    }
    if stroke.modifiers.shift {
        flags |= Flags::Shift;
    }
    let key = match stroke.key.as_str() {
        "↓" => char::from_u32(NSDownArrowFunctionKey)?.to_string(),
        "enter" => "\r".into(),
        "backspace" => "\u{7f}".into(),
        "space" => " ".into(),
        s if s.len() == 1 => s.to_owned(),
        s => {
            let n = s.strip_prefix('f')?.parse::<u32>().ok()?;
            char::from_u32(NSF1FunctionKey + n - 1)?.to_string()
        }
    };
    Some((key, flags))
}
