use super::strip::Drag;
use super::*;

mod empty;
mod hit;
mod pane;
pub(crate) use hit::WindowAreas;
pub(super) use hit::{DesktopDrop, INSERTION_WIDTH, Landing, Release};

#[derive(Clone)]
pub(super) struct Target {
    pub(super) handle: AnyWindowHandle,
    pub(super) owner: WeakEntity<Workspace>,
}

#[derive(Default)]
struct Windows(Vec<Target>);
impl Global for Windows {}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod drag_test;
#[cfg(all(test, windows))]
mod native_test;
#[cfg(test)]
mod tests;

impl Workspace {
    pub(crate) fn register_window(win: &Window, cx: &mut Context<Self>) {
        let target = Target {
            handle: win.window_handle(),
            owner: cx.weak_entity(),
        };
        let registry = cx.default_global::<Windows>();
        registry.0.retain(|t| t.owner.upgrade().is_some());
        registry.0.push(target);
    }

    pub(super) fn other_windows(cx: &Context<Self>) -> Vec<(String, Target)> {
        let Some(registry) = cx.try_global::<Windows>() else {
            return Vec::new();
        };
        registry
            .0
            .iter()
            .enumerate()
            .filter_map(|(i, target)| {
                let owner = target.owner.upgrade()?;
                if owner.entity_id() == cx.entity_id() {
                    return None;
                }
                let w = owner.read(cx);
                let name = if w.files.is_empty() {
                    label("window.empty").to_string()
                } else {
                    w.display_name(w.active, cx)
                };
                Some((
                    format!("{} {} · {name}", label("tabs.to_window"), i + 1),
                    target.clone(),
                ))
            })
            .collect()
    }

    pub(crate) fn workspaces(cx: &App) -> impl Iterator<Item = Entity<Self>> + '_ {
        cx.try_global::<Windows>()
            .into_iter()
            .flat_map(|w| w.0.iter())
            .filter_map(|t| t.owner.upgrade())
    }

    pub(crate) fn other_workspaces(cx: &Context<Self>) -> Vec<Entity<Self>> {
        Self::workspaces(cx)
            .filter(|w| w.entity_id() != cx.entity_id())
            .collect()
    }

    pub(crate) fn workspace_window(
        folder: Location,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Self>)>> {
        Self::open_native_window(folder, None, None, false, cx)
    }

    pub(crate) fn open_native_window(
        folder: Location,
        bounds: Option<WindowBounds>,
        display_id: Option<DisplayId>,
        empty: bool,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Self>)>> {
        let bounds = bounds.unwrap_or_else(|| {
            WindowBounds::Windowed(Bounds::centered(None, size(px(1060.), px(700.)), cx))
        });
        let options = crate::workspace_options(bounds, display_id);
        gpui_kit::open_window(options, cx, move |win, cx| {
            Self::build_window(folder, empty, win, cx)
        })
    }

    fn build_window(folder: Location, empty: bool, win: &mut Window, cx: &mut App) -> Entity<Self> {
        let workspace = cx.new(|cx| Self::init_workspace(folder, true, empty, win, cx));
        let closing = workspace.downgrade();
        win.on_window_should_close(cx, move |win, cx| {
            closing
                .update(cx, |w, cx| w.request_exit(win, cx))
                .unwrap_or(true)
        });
        win.activate_window();
        workspace
    }

    // Promote the exact window shown during the gesture. Until now it has
    // owned neither a registered workspace nor any terminal connection.
    pub(super) fn drop_into_preview(
        &mut self,
        source: Drag,
        handle: AnyWindowHandle,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.detach_drag(source, cx).is_none() {
            let _ = handle.update(cx, |_, other, _| other.remove_window());
            return;
        }
        let folder = self.local.clone();
        let Ok(destination) = handle.update(cx, |_, other, cx| {
            let workspace = Self::build_window(folder, true, other, cx);
            other.replace_root(cx, |win, cx| {
                gpui_kit::base::Root::new(workspace.clone(), win, cx)
            });
            workspace
        }) else {
            return;
        };
        let target = Target {
            handle,
            owner: destination.downgrade(),
        };
        self.transfer_drag(source, &target, None, win, cx);
        if destination.read(cx).files.is_empty() {
            let _ = handle.update(cx, |_, other, _| other.remove_window());
        }
    }

    pub(crate) fn new_window(
        &mut self,
        move_id: Option<TabId>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_window_at(move_id.map(Drag::Tab), None, win, cx)
    }

    pub(super) fn new_window_at(
        &mut self,
        move_id: Option<Drag>,
        position: Option<(WindowBounds, DisplayId)>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = if let Some(id) = move_id {
            let Some(moving) = self.detach_drag(id, cx) else {
                return;
            };
            let panes = moving
                .iter()
                .map(|t| self.files[t].pane.entity_id())
                .collect::<Vec<_>>();
            Some((id, moving, panes))
        } else {
            None
        };
        let folder = self
            .files
            .get(&self.active)
            .map(|s| s.pane.read(cx).folder().clone())
            .filter(|f| !f.source.is_remote())
            .unwrap_or_else(|| self.local.clone());
        // Keep a useful exposed strip when the user creates another window
        // on the same display, even if the current one is already centered.
        let position = position.or_else(|| {
            let screen = win.display(cx)?;
            let area = screen.visible_bounds();
            let mut bounds = Bounds::centered(
                Some(screen.id()),
                size(
                    px(1060.).min(area.size.width),
                    px(700.).min(area.size.height),
                ),
                cx,
            );
            let offset = if win.bounds().left() >= bounds.left() {
                -px(44.)
            } else {
                px(44.)
            };
            bounds.origin.x = (bounds.origin.x + offset)
                .max(area.left())
                .min((area.right() - bounds.size.width).max(area.left()));
            Some((WindowBounds::Windowed(bounds), screen.id()))
        });
        let (bounds, display) = position.unzip();
        let open = Self::open_native_window(folder, bounds, display, true, cx);
        cx.spawn_in(win, async move |owner, cx| {
            let (handle, destination) = match open.await {
                Ok(window) => window,
                Err(error) => {
                    let _ = owner.update(cx, |w, cx| {
                        w.notice = Some(error.to_string());
                        cx.notify();
                    });
                    return;
                }
            };
            let Some((id, moving, panes)) = anchor else {
                return; // A manually opened window starts empty.
            };
            // A late preview can render the source workspace and then close.
            // Use the window that started the drag, not the last one to render it.
            let _ = cx.update(|win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    if moving.iter().zip(panes).all(|(t, pane)| {
                        w.files
                            .get(t)
                            .is_some_and(|slot| slot.pane.entity_id() == pane)
                    }) && w.detach_drag(id, cx).as_ref() == Some(&moving)
                    {
                        let target = Target {
                            handle,
                            owner: destination.downgrade(),
                        };
                        w.transfer_drag(id, &target, None, win, cx);
                    }
                });
            });
            let _ = handle.update(cx, |_, other, cx| {
                if destination.read(cx).files.is_empty() {
                    other.remove_window();
                }
            });
        })
        .detach();
    }

    fn detach_drag(&mut self, source: Drag, cx: &mut Context<Self>) -> Option<Vec<TabId>> {
        match source {
            Drag::Tab(id) => self.detach_selection(id, cx),
            Drag::Group(group) => self
                .movable_pane(group, cx)
                .then(|| self.groups[&group].tabs.clone()),
        }
    }

    fn detach_selection(&mut self, id: TabId, cx: &mut Context<Self>) -> Option<Vec<TabId>> {
        self.files.get(&id)?;
        let moving = self.groups[&self.group(id)].moving(id);
        moving
            .iter()
            .all(|&t| self.can_detach(t, &[t], cx))
            .then_some(moving)
    }

    fn can_detach(&mut self, id: TabId, moving: &[TabId], cx: &mut Context<Self>) -> bool {
        let Some(slot) = self.files.get(&id) else {
            return false;
        };
        if slot.pane.read(cx).renaming(cx) {
            self.notice = Some(label("status.working"));
            cx.notify();
            return false;
        }
        if slot.attempt.is_some() {
            return false;
        }
        if let Some(shell) = &slot.shell
            && self
                .files
                .iter()
                .any(|(tab, s)| !moving.contains(tab) && s.shell.as_ref() == Some(shell))
        {
            self.notice = Some(label("tabs.shared_shell"));
            cx.notify();
            return false;
        }
        true
    }

    pub(super) fn transfer_to_window(
        &mut self,
        id: TabId,
        target: &Target,
        landing: Option<Landing>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(destination) = target.owner.upgrade() else {
            return;
        };
        if destination.entity_id() == cx.entity_id() {
            return;
        }
        let Some(moving) = self.detach_selection(id, cx) else {
            return;
        };
        // Check the target before touching the source. It may have been
        // closed or opened a modal since the drag or menu was started.
        let group = self.group(id);
        let marked = self.groups[&group].marked.contains(&id);
        let moved = target.handle.update(cx, |_, other, cx| {
            if other.has_active_dialog(cx) {
                return false;
            }
            destination.update(cx, |w, cx| {
                let mut landing = landing;
                let mut attached = Vec::with_capacity(moving.len());
                let mut focus = w.active;
                for &tab in &moving {
                    let slot = self.files.remove(&tab).unwrap();
                    w.attach_tab(slot, landing, other, cx);
                    attached.push(w.active);
                    if tab == id {
                        focus = w.active;
                    }
                    // A split creates just one pane for the whole selection.
                    if landing.is_some_and(|to| to.placement.edge().is_some()) {
                        landing = Some(Landing::append(w.group(w.active)));
                    }
                }
                if marked {
                    let dest = w.group(focus);
                    w.groups.get_mut(&dest).unwrap().set_marks(&attached, focus);
                    w.select_tab(focus, other, cx);
                }
            });
            true
        });
        if !moved.unwrap_or(false) {
            return;
        }
        self.finish_tab_transfer(group, &moving, target, &destination, win, cx);
    }

    fn finish_tab_transfer(
        &mut self,
        group: PaneId,
        moving: &[TabId],
        target: &Target,
        destination: &Entity<Self>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_preview();
        self.expanded = false;
        let original = self.groups.get_mut(&group).unwrap();
        for &tab in moving {
            original.remove(tab);
        }
        let next = if original.tabs.is_empty() {
            self.groups.remove(&group);
            let neighbor = self.layout.neighbor(group);
            if neighbor.is_some() {
                self.layout.close(group);
            }
            neighbor.map(|key| self.groups[&key].active)
        } else {
            Some(original.active)
        };
        if moving.contains(&self.active) {
            if let Some(next) = next {
                self.select_tab(next, win, cx);
            } else {
                self.reset_empty_window(win, cx);
            }
        }
        self.recent.retain(|t| !moving.contains(t));
        self.layout_epoch += 1;
        if self.files.is_empty()
            && self.editor.as_ref().is_some_and(|editor| {
                let editor = editor.read(cx);
                editor.busy || !editor.dirty_names(cx).is_empty()
            })
        {
            // The editor belongs to this window and needs a local pane to
            // present a draft. Keep it reachable without discarding changes.
            self.first_tab(self.local.clone(), win, cx);
            self.show_documents(cx);
        }
        if self.files.is_empty() && !win.has_active_dialog(cx) {
            // This window's contents now belong to the receiver. Run the usual
            // draft/transfer checks, but don't save an empty desktop on exit.
            let primary = !self.secondary_window;
            self.secondary_window = true;
            if !self.request_exit(win, cx) {
                self.secondary_window = !primary;
                cx.notify();
                return;
            }
            cx.default_global::<Windows>()
                .0
                .retain(|w| w.handle != win.window_handle());
            destination.update(cx, |w, cx| {
                if primary {
                    w.secondary_window = false;
                    w.closed_windows.append(&mut self.closed_windows);
                    w.layout_writer = self.layout_writer.clone();
                }
                w.schedule_layout_save(cx);
            });
            win.remove_window();
        }
        let _ = target
            .handle
            .update(cx, |_, other, _| other.activate_window());
        cx.notify();
    }

    fn attach_tab(
        &mut self,
        mut slot: FileSlot,
        landing: Option<Landing>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_preview();
        let id = self.next_id;
        self.next_id += 1;
        if self.groups.is_empty() {
            self.layout = Layout::Pane(id);
            self.groups.insert(id, Group::new(id));
        } else {
            let Landing {
                group,
                before,
                placement,
            } = landing
                .filter(|to| self.groups.contains_key(&to.group))
                .unwrap_or_else(|| Landing::append(self.group(self.active)));
            if let Some((axis, first)) = placement.edge() {
                self.layout.split(group, id, axis);
                if first {
                    self.layout.dock(id, group, None);
                }
                self.groups.insert(id, Group::new(id));
                self.solo = false;
            } else {
                let tabs = &mut self.groups.get_mut(&group).unwrap().tabs;
                let index = before.and_then(|t| tabs.iter().position(|&n| n == t));
                tabs.insert(index.unwrap_or(tabs.len()), id);
            }
        }
        self.activities.adopt_pane(&slot.pane, win, cx);
        // An in-flight launch remains bound to its original window.
        slot.resume_state.set(None);
        slot._events = Self::subscribe_pane(id, &slot.pane, win, cx);
        slot.command = slot
            .command
            .map(|command| command.rebind(id, &slot.pane, win, cx));
        if let Some(shell) = &slot.shell {
            let owner = cx.weak_entity();
            shell.update(cx, |s, cx| s.rebind(owner, win, cx));
            if !slot.terminal_tab {
                self.mode = view::WorkMode::Both;
            }
        }
        self.files.insert(id, slot);
        self.refresh_tab_columns(id, cx);
        self.number_connection_tab(id);
        self.select_tab(id, win, cx);
        self.layout_epoch += 1;
        cx.notify();
    }

    pub(crate) fn tab_keys(
        &mut self,
        key: &Keystroke,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = key.modifiers;
        if key.key == "escape" && cx.has_active_drag() {
            Self::cancel_tab_capture(win, cx);
            cx.stop_active_drag(win);
            return true;
        }
        let command = m.platform && cx.platform_info().is_mac() && !m.control;
        if command && !m.alt && !m.shift && key.key == "n" {
            self.new_window(None, win, cx);
            return true;
        }
        let select_tab = if cx.platform_info().is_mac() {
            command && !m.alt
        } else {
            m.alt && !m.platform && !m.control
        };
        if select_tab
            && !m.shift
            && key.key.len() == 1
            && let Ok(digit) = key.key.parse::<usize>()
        {
            let index = (digit + 9) % 10;
            if let Some(&id) = self.groups[&self.group(self.active)].tabs.get(index) {
                self.select_single_tab(id, win, cx);
            }
            return true;
        }
        if (m.control || command) && m.alt && !m.shift {
            match key.key.as_str() {
                "n" if !command => self.new_window(None, win, cx),
                "k" => self.lock_dialog(self.active, false, win, cx),
                "w" => self.new_window(Some(self.active), win, cx),
                "tab" => {
                    if let Some(&id) = self
                        .recent
                        .iter()
                        .rev()
                        .find(|&&id| id != self.active && self.files.contains_key(&id))
                    {
                        self.select_single_tab(id, win, cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        false
    }
}
