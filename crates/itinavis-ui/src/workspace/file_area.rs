//! File pane focus and actions dispatched while the file area is active.
use super::*;
use crate::actions::*;

impl Workspace {
    pub(crate) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The Escape binding can run before the raw tab key handler.
        if Self::cancel_tab_capture(window, cx) || self.dismiss_sidebar(window, cx) {
            return;
        }
        if cx.stop_active_drag(window) || self.divider.is_some() {
            self.divider = None;
            cx.notify();
            return;
        }
        if self.interrupt_listing(cx) {
            window.focus(&self.focus, cx);
            return;
        }
        if !self.dismiss_operations() {
            if self.expanded {
                self.expanded = false;
            } else if self.dismiss_preview().is_none() {
                if self.active_pane(cx).map_open() {
                    self.update_pane(cx, FilePane::toggle_map);
                } else {
                    self.notice = None;
                }
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn file_area(
        &self,
        aura: Option<&Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .relative()
            .child(
                div()
                    .absolute()
                    .track_focus(&self.focus)
                    .key_context(WORKSPACE_CONTEXT)
                    .on_key_down(cx.listener(|w, event: &KeyDownEvent, win, cx| {
                        let key = &event.keystroke;
                        let mods = key.modifiers;
                        if mods.control || mods.alt || mods.platform || mods.function {
                            return;
                        }
                        let text = key.key_char.as_deref().unwrap_or(&key.key);
                        let mut chars = text.chars();
                        if let Some(letter) = chars.next()
                            && chars.next().is_none()
                            && letter.is_alphabetic()
                            && w.active_pane(cx).ready()
                        {
                            w.update_pane(cx, |p, cx| p.step_letter(letter, cx));
                            win.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
                    .on_action(
                        cx.listener(|w, _: &component::menu::ShowContextMenu, win, cx| {
                            w.update_pane(cx, |p, cx| p.open_context(win, cx))
                        }),
                    ),
            )
            .on_action(cx.listener(|w, _: &PreviousEntry, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(false, false, cx))
            }))
            .on_action(cx.listener(|w, _: &NextEntry, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(true, false, cx))
            }))
            .on_action(
                cx.listener(|w, _: &MarkRange, _, cx| w.update_pane(cx, FilePane::mark_range)),
            )
            .on_action(cx.listener(|w, _: &ExtendUp, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(false, true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendDown, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(true, true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendLeft, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_side(false, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendRight, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_side(true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendHome, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_selection(isize::MIN, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendEnd, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_selection(isize::MAX, cx))
            }))
            .on_action(cx.listener(|w, _: &PageBack, _, cx| {
                w.update_pane(cx, |p, cx| p.page(false, false, cx))
            }))
            .on_action(cx.listener(|w, _: &PageForward, _, cx| {
                w.update_pane(cx, |p, cx| p.page(true, false, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendPageBack, _, cx| {
                w.update_pane(cx, |p, cx| p.page(false, true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendPageForward, _, cx| {
                w.update_pane(cx, |p, cx| p.page(true, true, cx))
            }))
            .on_action(
                cx.listener(|w, _: &FindFiles, win, cx| w.perform(menus::Item::Search, win, cx)),
            )
            .on_action(cx.listener(|w, _: &FirstItem, _, cx| {
                w.update_pane(cx, |p, cx| p.step(isize::MIN, cx))
            }))
            .on_action(cx.listener(|w, _: &LastItem, _, cx| {
                w.update_pane(cx, |p, cx| p.step(isize::MAX, cx))
            }))
            .on_action(
                cx.listener(|w, _: &OpenEntry, win, cx| w.perform(menus::Item::Open, win, cx)),
            )
            .on_action(cx.listener(|w, _: &OpenExternalEntry, _, cx| {
                w.update_pane(cx, FilePane::open_external);
            }))
            .on_action(
                cx.listener(|w, _: &ParentFolder, _, cx| w.update_pane(cx, FilePane::parent)),
            )
            .on_action(
                cx.listener(|w, _: &RefreshFolder, win, cx| {
                    w.perform(menus::Item::Refresh, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &Mark, win, cx| w.perform(menus::Item::Mark, win, cx)))
            .on_action(cx.listener(|w, _: &MarkAll, win, cx| w.perform(menus::Item::All, win, cx)))
            .on_action(
                cx.listener(|w, _: &Measure, win, cx| w.perform(menus::Item::Measure, win, cx)),
            )
            .on_action(cx.listener(|w, _: &SizeMap, win, cx| w.perform(menus::Item::Map, win, cx)))
            .on_action(
                cx.listener(|w, _: &ScanDetails, win, cx| w.perform(menus::Item::Details, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &GoBack, _, cx| w.update_pane(cx, |p, cx| p.history(false, cx))),
            )
            .on_action(
                cx.listener(|w, _: &GoForward, _, cx| {
                    w.update_pane(cx, |p, cx| p.history(true, cx))
                }),
            )
            .on_action(
                cx.listener(|w, _: &SortSize, _, cx| w.update_pane(cx, |p, cx| p.sort(true, cx))),
            )
            .on_action(
                cx.listener(|w, _: &SortName, _, cx| w.update_pane(cx, |p, cx| p.sort(false, cx))),
            )
            .on_action(cx.listener(|w, _: &NextPane, win, cx| w.next_pane(win, cx)))
            .on_action(cx.listener(|w, _: &ContinuePaneCycle, win, cx| {
                if w.cycling_panes_from_terminal {
                    w.next_pane(win, cx);
                } else {
                    // Allow the root's normal reverse focus traversal.
                    cx.propagate();
                }
            }))
            .on_action(
                cx.listener(|w, _: &TogglePreview, win, cx| w.perform(menus::Item::Quick, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &ToggleHidden, win, cx| w.perform(menus::Item::Hidden, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &BranchView, win, cx| w.perform(menus::Item::Branch, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &BriefList, win, cx| w.perform(menus::Item::Brief, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &DetailedList, win, cx| {
                    w.perform(menus::Item::Detailed, win, cx)
                }),
            )
            .on_action(
                cx.listener(|w, _: &SwapPanes, win, cx| w.perform(menus::Item::Swap, win, cx)),
            )
            .on_action(cx.listener(|w, _: &LeftDrive, win, cx| w.open_drives(Some(0), win, cx)))
            .on_action(cx.listener(|w, _: &RightDrive, win, cx| w.open_drives(Some(1), win, cx)))
            .on_action(
                cx.listener(|w, _: &ActiveDrive, win, cx| w.perform(menus::Item::Drive, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &ViewFile, win, cx| w.perform(menus::Item::View, win, cx)),
            )
            .on_action(cx.listener(|w, _: &EntryProperties, win, cx| {
                w.perform(menus::Item::Properties, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &EditFile, win, cx| w.perform(menus::Item::Edit, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &CopyFile, win, cx| w.perform(menus::Item::Copy, win, cx)),
            )
            .on_action(cx.listener(|w, _: &CopyFilesToClipboard, win, cx| {
                w.copy_files_to_clipboard(win, cx)
            }))
            .on_action(cx.listener(|w, _: &PasteFiles, win, cx| w.paste_files(win, cx)))
            .on_action(
                cx.listener(|w, _: &MoveFile, win, cx| w.perform(menus::Item::Move, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &DeleteFile, win, cx| w.perform(menus::Item::Delete, win, cx)),
            )
            .on_action(cx.listener(|w, _: &DeleteFilePermanently, win, cx| {
                w.perform(menus::Item::DeletePermanently, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &NewFolder, win, cx| w.perform(menus::Item::Create, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &RenameEntry, win, cx| w.perform(menus::Item::Rename, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &RenameBatch, win, cx| w.perform(menus::Item::Batch, win, cx)),
            )
            .on_action(cx.listener(|w, _: &MainMenu, win, cx| w.first_menu(win, cx)))
            .on_action(cx.listener(|w, _: &ShortcutHelp, win, cx| {
                w.perform(menus::Item::Shortcuts, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &OpenPath, win, cx| w.perform(menus::Item::Path, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &FilterEntries, win, cx| {
                    w.perform(menus::Item::Filter, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &ClearFilter, win, cx| {
                w.perform(menus::Item::ClearFilter, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &Bookmarks, win, cx| w.perform(menus::Item::Bookmarks, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &ChangeView, win, cx| {
                    w.perform(menus::Item::Workspace, win, cx)
                }),
            )
            .on_action(
                cx.listener(|w, _: &StartupView, win, cx| w.perform(menus::Item::Startup, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &TerminalColors, win, cx| {
                    w.perform(menus::Item::Colors, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &NavigateLeft, _, cx| {
                w.update_pane(cx, |p, cx| p.navigate_side(false, cx))
            }))
            .on_action(cx.listener(|w, _: &NavigateRight, _, cx| {
                w.update_pane(cx, |p, cx| p.navigate_side(true, cx))
            }))
            .on_action(
                cx.listener(|w, _: &FindEntry, win, cx| w.perform(menus::Item::FindText, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &FindNext, win, cx| w.perform(menus::Item::Next, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &FocusCommand, win, cx| w.perform(menus::Item::Focus, win, cx)),
            )
            .on_action(cx.listener(|w, _: &LocalTerminal, win, cx| {
                w.perform(menus::Item::LocalShell, win, cx)
            }))
            .on_action(cx.listener(|w, _: &TerminalDispatch, win, cx| {
                w.perform(menus::Item::SendCommand, win, cx)
            }))
            .on_action(cx.listener(|w, _: &Dismiss, win, cx| w.dismiss(win, cx)))
            .child(if self.solo || self.active_pane(cx).activity_expanded(cx) {
                let visible = Layout::Pane(self.group(self.active));
                self.layout_view(&visible, None, aura, window, cx)
            } else {
                self.layout_view(
                    &self.layout,
                    self.divider_toolbar()
                        .then(|| self.toolbar(menus::Bar::Side, window, cx)),
                    aura,
                    window,
                    cx,
                )
            })
            .into_any_element()
    }
}
