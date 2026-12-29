//! Keyboard bindings for the workspace, search tabs and application commands.
use crate::{Workspace, menus, terminal};
use gpui_kit::*;

actions!(
    itinavis,
    [
        PreviousEntry,
        MarkRange,
        ExtendUp,
        ExtendDown,
        ExtendLeft,
        ExtendRight,
        ExtendHome,
        ExtendEnd,
        PageBack,
        PageForward,
        ExtendPageBack,
        ExtendPageForward,
        FindFiles,
        NextEntry,
        MainMenu,
        ToggleMenuWithAlt,
        ShortcutHelp,
        OpenEntry,
        OpenExternalEntry,
        ParentFolder,
        RefreshFolder,
        CopyFile,
        CopyFilesToClipboard,
        PasteFiles,
        NextPane,
        ContinuePaneCycle,
        TogglePreview,
        ToggleHidden,
        QuitItinavis,
        MinimizeWindow,
        BranchView,
        BriefList,
        DetailedList,
        Dismiss,
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        ReopenTab,
        LeftDrive,
        RightDrive,
        ActiveDrive,
        SwapPanes,
        SplitFiles,
        CloseFiles,
        ViewFile,
        EntryProperties,
        NewFolder,
        DeleteFile,
        DeleteFilePermanently,
        MoveFile,
        Mark,
        MarkAll,
        Measure,
        SizeMap,
        ScanDetails,
        GoBack,
        GoForward,
        Preferences,
        Connect,
        FocusCommand,
        LocalTerminal,
        TerminalDispatch,
        Operations,
        SortSize,
        SortName,
        FindEntry,
        FindNext,
        FirstItem,
        LastItem,
        OpenPath,
        ChangeView,
        StartupView,
        TerminalColors,
        NavigateLeft,
        NavigateRight,
        Bookmarks,
        FilterEntries,
        ClearFilter,
        RenameEntry,
        RenameBatch,
        EditFile
    ]
);

pub(crate) const WORKSPACE_CONTEXT: &str = "Workspace";
pub(crate) const SEARCH_CONTEXT: &str = "SearchTab";
pub(crate) const OFFLINE_TAB_CONTEXT: &str = "OfflineTab";

pub(crate) fn bind_keys(cx: &mut App) {
    Workspace::bind_tab_selection(cx);
    terminal::bind_input_keys(cx);
    menus::bind_context_menu(cx);
    // Let a login form, disconnected shell or search field keep its own
    // editing keys. Only tab switching is shared with the file list.
    for context in [Some(SEARCH_CONTEXT), Some(OFFLINE_TAB_CONTEXT)] {
        cx.bind_keys([
            KeyBinding::new("ctrl-tab", NextTab, context),
            KeyBinding::new("ctrl-shift-tab", PreviousTab, context),
        ]);
        if cx.platform_info().is_mac() {
            cx.bind_keys([
                KeyBinding::new("cmd-tab", NextTab, context),
                KeyBinding::new("cmd-shift-tab", PreviousTab, context),
            ]);
        }
    }
    let search = Some(SEARCH_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-t", NewTab, search),
        KeyBinding::new("ctrl-f", FindEntry, search),
        KeyBinding::new("alt-f7", FindFiles, search),
    ]);
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-t", NewTab, search),
            KeyBinding::new("cmd-f", FindEntry, search),
        ]);
    }
    let context = Some(WORKSPACE_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("f1", ShortcutHelp, context),
        KeyBinding::new("up", PreviousEntry, context),
        KeyBinding::new("shift-space", MarkRange, context),
        KeyBinding::new("shift-up", ExtendUp, context),
        KeyBinding::new("shift-down", ExtendDown, context),
        KeyBinding::new("shift-left", ExtendLeft, context),
        KeyBinding::new("shift-right", ExtendRight, context),
        KeyBinding::new("shift-home", ExtendHome, context),
        KeyBinding::new("shift-end", ExtendEnd, context),
        KeyBinding::new("pageup", PageBack, context),
        KeyBinding::new("pagedown", PageForward, context),
        KeyBinding::new("shift-pageup", ExtendPageBack, context),
        KeyBinding::new("shift-pagedown", ExtendPageForward, context),
        KeyBinding::new("alt-f7", FindFiles, context),
        KeyBinding::new("left", NavigateLeft, context),
        KeyBinding::new("right", NavigateRight, context),
        KeyBinding::new("down", NextEntry, context),
        KeyBinding::new("home", FirstItem, context),
        KeyBinding::new("end", LastItem, context),
        KeyBinding::new("enter", OpenEntry, context),
        KeyBinding::new(
            if cx.platform_info().is_mac() {
                "cmd-enter"
            } else {
                "ctrl-enter"
            },
            OpenExternalEntry,
            context,
        ),
        KeyBinding::new("backspace", ParentFolder, context),
        KeyBinding::new("f2", RenameEntry, context),
        KeyBinding::new("f3", ViewFile, context),
        KeyBinding::new("alt-enter", EntryProperties, context),
        KeyBinding::new("f4", EditFile, context),
        KeyBinding::new("f5", CopyFile, context),
        KeyBinding::new("f6", MoveFile, context),
        KeyBinding::new("shift-f6", RenameEntry, context),
        KeyBinding::new("f7", NewFolder, context),
        KeyBinding::new("f8", DeleteFile, context),
        KeyBinding::new("delete", DeleteFile, context),
        KeyBinding::new(
            if cx.platform_info().is_mac() {
                "cmd-alt-backspace"
            } else {
                "shift-delete"
            },
            DeleteFilePermanently,
            context,
        ),
        KeyBinding::new("escape", Dismiss, context),
        KeyBinding::new("alt-f1", LeftDrive, context),
        KeyBinding::new("alt-f2", RightDrive, context),
        KeyBinding::new("alt-d", ActiveDrive, context),
        KeyBinding::new("tab", NextPane, context),
        KeyBinding::new("shift-tab", ContinuePaneCycle, context),
        KeyBinding::new("insert", Mark, context),
        KeyBinding::new("space", Measure, context),
        KeyBinding::new("alt-left", GoBack, context),
        KeyBinding::new("alt-right", GoForward, context),
    ]);
    // Keep Control bindings available for existing keyboard layouts. On Mac
    // also bind the same translated shortcuts that the menus advertise.
    let mac = cx.platform_info().is_mac();
    let mut keys = Vec::new();
    macro_rules! command {
        ($key:literal, $action:expr) => {{
            keys.push(KeyBinding::new($key, $action, context));
            let mapped = itinavis::mac_binding($key);
            if mac && mapped != $key {
                keys.push(
                    KeyBinding::load(
                        &mapped,
                        Box::new($action),
                        Some(
                            KeyBindingContextPredicate::parse(WORKSPACE_CONTEXT)
                                .unwrap()
                                .into(),
                        ),
                        false,
                        None,
                        cx,
                    )
                    .expect("valid command shortcut"),
                );
            }
        }};
    }
    command!("ctrl-shift-l", ChangeView);
    command!("ctrl-alt-l", StartupView);
    command!("ctrl-shift-p", TerminalColors);
    command!("ctrl-r", RefreshFolder);
    command!("ctrl-c", CopyFilesToClipboard);
    command!("ctrl-v", PasteFiles);
    command!("ctrl-q", TogglePreview);
    command!("ctrl-m", RenameBatch);
    if mac || cx.platform_info().os == OperatingSystem::Windows {
        command!("ctrl-shift-.", ToggleHidden);
        // Native events can carry the shifted character without a Shift flag.
        // Map the physical period key through the current Windows layout.
        keys.push(
            KeyBinding::load(
                "ctrl->",
                Box::new(ToggleHidden),
                Some(
                    KeyBindingContextPredicate::parse(WORKSPACE_CONTEXT)
                        .unwrap()
                        .into(),
                ),
                true,
                None,
                cx,
            )
            .expect("valid shifted period shortcut"),
        );
        if mac {
            keys.push(KeyBinding::new("cmd->", ToggleHidden, context));
        }
    }
    command!("ctrl-b", BranchView);
    command!("ctrl-f1", BriefList);
    command!("ctrl-f2", DetailedList);
    command!("ctrl-t", NewTab);
    command!("ctrl-w", CloseTab);
    command!("ctrl-shift-t", SplitFiles);
    command!("ctrl-shift-w", CloseFiles);
    command!("ctrl-tab", NextTab);
    command!("ctrl-shift-tab", PreviousTab);
    command!("ctrl-alt-t", ReopenTab);
    command!("ctrl-u", SwapPanes);
    command!("ctrl-a", MarkAll);
    command!("ctrl-shift-s", SizeMap);
    command!("ctrl-shift-e", ScanDetails);
    command!("ctrl-f6", SortSize);
    command!("ctrl-f3", SortName);
    command!("ctrl-l", OpenPath);
    command!("ctrl-d", Bookmarks);
    command!("ctrl-f12", FilterEntries);
    command!("ctrl-f10", ClearFilter);
    command!("ctrl-f", FindEntry);
    command!("ctrl-g", FindNext);
    command!("ctrl-n", Connect);
    command!("ctrl-j", Operations);
    command!("ctrl-,", Preferences);
    command!("ctrl-down", FocusCommand);
    command!("ctrl-alt-p", LocalTerminal);
    command!("ctrl-shift-m", TerminalDispatch);
    cx.bind_keys(keys);
    if mac {
        bind_mac_application_keys(cx);
        let shell = Some(terminal::INPUT_CONTEXT);
        cx.bind_keys([
            KeyBinding::new("cmd-[", GoBack, context),
            KeyBinding::new("cmd-]", GoForward, context),
            KeyBinding::new("cmd-up", ParentFolder, context),
            KeyBinding::new("cmd-o", OpenEntry, context),
            KeyBinding::new("cmd-i", EntryProperties, context),
            KeyBinding::new("cmd-shift-n", NewFolder, context),
            KeyBinding::new("cmd-backspace", DeleteFile, context),
            KeyBinding::new("cmd-t", NewTab, shell),
            KeyBinding::new("cmd-w", CloseTab, shell),
            KeyBinding::new("cmd-shift-w", CloseFiles, shell),
            KeyBinding::new("cmd-shift-t", ReopenTab, shell),
            KeyBinding::new("cmd-alt-t", SplitFiles, shell),
            KeyBinding::new("cmd-alt-s", Connect, shell),
            KeyBinding::new("cmd-,", Preferences, shell),
            KeyBinding::new("cmd-j", Operations, shell),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("alt", ToggleMenuWithAlt, None),
            KeyBinding::new("f10", MainMenu, context),
            KeyBinding::new("f10", MainMenu, search),
        ]);
    }
}

fn bind_mac_application_keys(cx: &mut App) {
    menus::bind_native_commands(cx);
    cx.bind_keys([
        KeyBinding::new("cmd-q", QuitItinavis, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
    ]);
    // A key action runs inside the active window's update. Close windows
    // after dispatch so the originating window is also available.
    cx.on_action(|_: &QuitItinavis, cx| cx.defer(Workspace::quit_all));
    cx.on_action(|_: &MinimizeWindow, cx| {
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, win, _| win.minimize_window());
            });
        }
    });
}
