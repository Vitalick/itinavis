use super::*;

#[derive(Clone)]
pub(super) struct Target {
    handle: AnyWindowHandle,
    owner: WeakEntity<Workspace>,
}

#[derive(Default)]
struct Windows(Vec<Target>);
impl Global for Windows {}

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
                let name = w.display_name(w.active, cx);
                Some((
                    format!("{} {} · {name}", label("tab_to_window"), i + 1),
                    target.clone(),
                ))
            })
            .collect()
    }

    pub(crate) fn other_workspaces(cx: &Context<Self>) -> Vec<Entity<Self>> {
        cx.try_global::<Windows>()
            .into_iter()
            .flat_map(|w| w.0.iter())
            .filter(|t| t.owner.entity_id() != cx.entity_id())
            .filter_map(|t| t.owner.upgrade())
            .collect()
    }

    pub(crate) fn workspace_window(
        folder: Location,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Self>)>> {
        Self::positioned_window(folder, None, cx)
    }
    pub(super) fn positioned_window(
        folder: Location,
        bounds: Option<WindowBounds>,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Self>)>> {
        let options = WindowOptions {
            window_min_size: Some(size(px(760.), px(480.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Itinavis".into()),
                ..Default::default()
            }),
            window_bounds: Some(bounds.unwrap_or_else(|| {
                WindowBounds::Windowed(Bounds::centered(None, size(px(1060.), px(700.)), cx))
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |win, cx| {
            let workspace = cx.new(|cx| Self::open_workspace(folder, true, win, cx));
            let closing = workspace.downgrade();
            win.on_window_should_close(cx, move |win, cx| {
                closing
                    .update(cx, |w, cx| w.request_exit(win, cx))
                    .unwrap_or(true)
            });
            win.activate_window();
            workspace
        })
    }

    pub(crate) fn new_window(
        &mut self,
        move_id: Option<TabId>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = move_id
            && !self.can_detach(id, cx)
        {
            return;
        }
        let anchor = move_id.map(|id| (id, self.files[&id].pane.entity_id()));
        let folder = self
            .files
            .get(&self.active)
            .map(|s| s.pane.read(cx).folder().clone())
            .filter(|f| !f.source.is_remote())
            .unwrap_or_else(|| self.local.clone());
        let open = Self::workspace_window(folder, cx);
        cx.spawn_in(win, async move |owner, cx| {
            let result = open.await;
            let _ = owner.update_in(cx, |w, win, cx| match result {
                Ok((handle, destination)) => {
                    if let Some((id, pane)) = anchor
                        && w.files.get(&id).is_some_and(|s| s.pane.entity_id() == pane)
                    {
                        let target = Target {
                            handle,
                            owner: destination.downgrade(),
                        };
                        w.transfer_to_window(id, &target, true, win, cx);
                    }
                }
                Err(error) => {
                    w.notice = Some(error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn can_detach(&mut self, id: TabId, cx: &mut Context<Self>) -> bool {
        let Some(slot) = self.files.get(&id) else {
            return false;
        };
        if slot.attempt.is_some() {
            return false;
        }
        if let Some(shell) = &slot.shell
            && self
                .files
                .values()
                .filter(|s| s.shell.as_ref() == Some(shell))
                .count()
                > 1
        {
            self.notice = Some(label("tab_shared_shell"));
            cx.notify();
            return false;
        }
        true
    }

    pub(super) fn transfer_to_window(
        &mut self,
        id: TabId,
        target: &Target,
        replace: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(destination) = target.owner.upgrade() else {
            return;
        };
        if destination.entity_id() == cx.entity_id() || !self.can_detach(id, cx) {
            return;
        }
        self.dismiss_preview();
        self.expanded = false;
        let group = self.group(id);
        let mut pending = self.files.remove(&id);
        let next = if let Some(next) = self.groups.get_mut(&group).unwrap().remove(id) {
            next
        } else if let Some(neighbor) = self.layout.neighbor(group) {
            self.layout.close(group);
            self.groups.remove(&group);
            self.groups[&neighbor].active
        } else {
            let placeholder = self.next_id;
            self.next_id += 1;
            self.groups.insert(group, Group::new(placeholder));
            self.add_files(placeholder, self.local.clone(), win, cx);
            placeholder
        };
        if self.active == id {
            self.select_tab(next, win, cx);
        }
        self.recent.retain(|&t| t != id);
        self.layout_epoch += 1;
        let _ = target.handle.update(cx, |_, other, cx| {
            if other.has_active_dialog(cx) {
                return;
            }
            destination.update(cx, |w, cx| {
                w.attach_tab(pending.take().unwrap(), replace, other, cx);
                other.activate_window();
            });
        });
        if let Some(slot) = pending {
            // A destination can disappear while its menu is open.
            self.attach_tab(slot, false, win, cx);
        }
        cx.notify();
    }

    fn attach_tab(
        &mut self,
        mut slot: FileSlot,
        replace: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = self.group(self.active);
        let id = self.next_id;
        self.next_id += 1;
        if replace && self.files.len() == 1 && self.active == 0 {
            self.groups.insert(group, Group::new(id));
            self.files.remove(&0);
        } else {
            self.groups.get_mut(&group).unwrap().tabs.push(id);
        }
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
        if key.key == "escape" && cx.stop_active_drag(win) {
            return true;
        }
        if m.alt
            && !m.control
            && !m.shift
            && key.key.len() == 1
            && let Ok(digit) = key.key.parse::<usize>()
        {
            let index = (digit + 9) % 10;
            if let Some(&id) = self.groups[&self.group(self.active)].tabs.get(index) {
                self.select_tab(id, win, cx);
            }
            return true;
        }
        if m.control && m.alt && !m.shift {
            match key.key.as_str() {
                "n" => self.new_window(None, win, cx),
                "k" => self.lock_dialog(self.active, false, win, cx),
                "w" => self.new_window(Some(self.active), win, cx),
                "tab" => {
                    if let Some(&id) = self
                        .recent
                        .iter()
                        .rev()
                        .find(|&&id| id != self.active && self.files.contains_key(&id))
                    {
                        self.select_tab(id, win, cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        false
    }
}
