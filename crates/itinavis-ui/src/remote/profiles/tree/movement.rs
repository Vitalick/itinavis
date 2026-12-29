use super::*;
use sidebar_tree::DropPosition;
use std::cell::RefCell;

struct ServerDrag {
    source: Target,
    owner: EntityId,
    // Resolve only when the pointer crosses the drag threshold. A reorder
    // (including a row set to Both) can have no valid pane destination.
    requests: RefCell<Vec<Request>>,
}

impl Workspace {
    pub(crate) fn server_drop_target<E: InteractiveElement>(
        &self,
        pane: E,
        id: PaneId,
        cx: &Context<Self>,
    ) -> E {
        let Some(manager) = &self.servers else {
            return pane;
        };
        let owner = manager.entity_id();
        pane.drag_over::<ServerDrag>(move |style, drag, _, cx| {
            if drag.owner == owner && !drag.requests.borrow().is_empty() {
                style.border_2().border_color(cx.theme().primary)
            } else {
                style
            }
        })
        .on_drop(cx.listener(move |w, drag: &ServerDrag, win, cx| {
            if let Some(manager) = w.servers.as_ref().filter(|m| m.entity_id() == drag.owner)
                && w.files.contains_key(&id)
            {
                manager.update(cx, |m, cx| {
                    m.open_server_tabs(drag.requests.take(), id, Destination::Tab, win, cx)
                });
            }
        }))
    }
}

struct DragLabel(String);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .rounded_sm()
            .bg(cx.theme().popover)
            .text_sm()
            .child(self.0.clone())
    }
}

impl Row<'_> {
    pub(super) fn target(&self) -> Target {
        match self {
            Self::Server(p, _) => Target::Profile(p.id),
            Self::Group(path, _) => Target::Group(path.to_string()),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Server(p, _) => &p.name,
            Self::Group(path, _) => path.rsplit('/').next().unwrap_or(path),
        }
    }
}

pub(super) fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub(super) fn join(group: &str, name: &str) -> String {
    if group.is_empty() {
        name.to_owned()
    } else {
        format!("{group}/{name}")
    }
}

impl Store {
    pub(super) fn sort_children(&self, children: &mut [Row<'_>]) {
        if self.order == TreeOrder::Manual {
            if !self.manual.is_empty() {
                children.sort_by_cached_key(|row| {
                    self.manual
                        .get(&row.target())
                        .copied()
                        .unwrap_or(usize::MAX)
                });
            }
        } else {
            // Keep folders before profiles in both automatic modes.
            children.sort_by(|a, b| {
                matches!(a, Row::Server(..))
                    .cmp(&matches!(b, Row::Server(..)))
                    .then_with(|| self.order.compare(a.name(), b.name()))
            });
        }
    }
}

fn destination<'a>(
    data: &'a Catalog,
    source: &Target,
    target: &'a Target,
    position: DropPosition,
) -> Option<&'a str> {
    if source == target {
        return None;
    }
    let folder = match (target, position) {
        (Target::Group(path), DropPosition::Inside) => path.as_str(),
        (Target::Group(path), _) => parent(path),
        (Target::Profile(id), _) => &data.profile(*id)?.group,
        _ => return None,
    };
    if let Target::Group(path) = source
        && group_contains(path, folder)
    {
        return None;
    }
    Some(folder)
}

impl Manager {
    fn tree_order(&self, store: &Store) -> Vec<Target> {
        let mut rows = Vec::new();
        self.branches("", 0, "", true, &mut rows, store);
        rows.into_iter().map(|row| row.target()).collect()
    }

    pub(super) fn reset_order(&self, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            store.order = TreeOrder::Alphabetic;
            store.set_manual_order(self.tree_order(store));
            store.save_tree(cx);
            cx.notify();
        });
    }

    pub(super) fn reorder(&mut self, id: u64, up: bool, win: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let Some(profile) = store.data.profile(id) else {
            return;
        };
        let siblings = self
            .tree_order(store)
            .into_iter()
            .filter(|target| match target {
                Target::Profile(other) => store
                    .data
                    .profile(*other)
                    .is_some_and(|p| p.group == profile.group),
                Target::Group(path) => parent(path) == profile.group,
                _ => false,
            })
            .collect::<Vec<_>>();
        let source = Target::Profile(id);
        let Some(i) = siblings.iter().position(|t| t == &source) else {
            return;
        };
        let Some(target) = siblings.get(if up { i.wrapping_sub(1) } else { i + 1 }) else {
            return;
        };
        self.move_row(
            &source,
            target,
            if up {
                DropPosition::Before
            } else {
                DropPosition::After
            },
            win,
            cx,
        );
    }

    fn move_row(
        &mut self,
        source: &Target,
        target: &Target,
        position: DropPosition,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.read(cx);
        if store.busy || store.path.is_none() {
            return;
        }
        let Some(group) = destination(&store.data, source, target, position).map(str::to_owned)
        else {
            return;
        };
        let mut manual = self.tree_order(store);
        let Some(index) = manual.iter().position(|row| row == source) else {
            return;
        };
        manual.remove(index);
        let Some(index) = manual.iter().position(|row| row == target) else {
            return;
        };
        let at = match position {
            DropPosition::Inside => manual.len(),
            DropPosition::Before => index,
            DropPosition::After => index + 1,
        };
        manual.insert(at, source.clone());
        let mut next = store.data.clone();
        match source {
            Target::Profile(id) => {
                let Some(profile) = next.profiles.iter_mut().find(|p| p.id == *id) else {
                    return;
                };
                profile.group.clone_from(&group);
            }
            Target::Group(path) if parent(path) != group => {
                let new = join(&group, path.rsplit('/').next().unwrap_or(path));
                if let Err(key) = next.rename_group(path, &new) {
                    self.error = Some(key);
                    cx.notify();
                    return;
                }
                for row in &mut manual {
                    if let Target::Group(name) = row
                        && group_contains(path, name)
                    {
                        name.replace_range(..path.len(), &new);
                    }
                }
            }
            Target::Group(_) => {}
            _ => return,
        }
        self.collapsed_search_groups.remove(&group);
        if next == store.data {
            self.store
                .update(cx, |s, cx| s.finish_move(manual, group, cx));
        } else {
            self.commit_catalog(next, None, CatalogChange::Move(manual, group), win, cx);
        }
    }

    pub(in crate::remote::profiles) fn server_drag_source<E: StatefulInteractiveElement>(
        &self,
        row: E,
        source: Target,
        mode: Option<Mode>,
        cx: &Context<Self>,
    ) -> E {
        let store = self.store.read(cx);
        if store.busy || store.path.is_none() || (!self.sidebar && self.filter != Filter::All) {
            return row;
        }
        let owner = cx.weak_entity();
        let drag = ServerDrag {
            source,
            owner: cx.entity_id(),
            requests: RefCell::default(),
        };
        row.on_drag(drag, move |drag, _, _, cx| {
            let name = owner
                .update(cx, |m, cx| {
                    m.server_context.insertion = None;
                    m.server_context.pending_rename = None;
                    cx.notify();
                    let store = m.store.read(cx);
                    let (name, single) = match &drag.source {
                        Target::Profile(id) => {
                            let name = store
                                .data
                                .profile(*id)
                                .map(|p| p.name.clone())
                                .unwrap_or_default();
                            (name, (!store.checked.contains(id)).then_some(*id))
                        }
                        Target::Selection => (mode.map(Mode::list_label).unwrap_or_default(), None),
                        Target::Group(path) => {
                            return path.rsplit('/').next().unwrap_or(path).to_owned();
                        }
                        Target::All => return String::new(),
                    };
                    // Never start part of a batch when one of the rows would
                    // open a pair of tabs. Row reordering remains available.
                    if m.sidebar
                        && let Ok(requests) = m.server_requests(single, mode, cx)
                        && !requests.iter().any(|r| r.prefs.mode == Some(Mode::Both))
                    {
                        let count = requests.len();
                        drag.requests.replace(requests);
                        if count > 1 || drag.source == Target::Selection {
                            return label("common.marked_count")
                                .replace("{count}", &count.to_string());
                        }
                    }
                    name
                })
                .unwrap_or_default();
            cx.new(|_| DragLabel(name))
        })
    }

    pub(super) fn row_drop_target(
        &self,
        row: Stateful<Div>,
        target: Target,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let store = self.store.read(cx);
        if self.filter != Filter::All || store.busy || store.path.is_none() {
            return row;
        }
        let folder = matches!(target, Target::Group(_));
        let indicator = self
            .server_context
            .insertion
            .as_ref()
            .filter(|(item, _)| item == &target && cx.has_active_drag())
            .map(|(_, pos)| *pos);
        let hover = target.clone();
        row.relative()
            .when_some(indicator, |row, pos| {
                row.child(pos.indicator(cx).id("server-drop-target").test_support())
            })
            .on_drag_move(
                cx.listener(move |m, event: &DragMoveEvent<ServerDrag>, _, cx| {
                    let drag = event.drag(cx);
                    let pointer = event.event.position;
                    if !event.bounds.contains(&pointer) {
                        if m.server_context
                            .insertion
                            .as_ref()
                            .is_some_and(|(t, _)| t == &hover)
                        {
                            m.server_context.insertion = None;
                            cx.notify();
                        }
                        return;
                    }
                    let pos = DropPosition::at(event.bounds, pointer.y, folder);
                    if drag.owner == cx.entity_id()
                        && drag.source != Target::Selection
                        && destination(&m.store.read(cx).data, &drag.source, &hover, pos).is_some()
                    {
                        let insertion = Some((hover.clone(), pos));
                        if m.server_context.insertion != insertion {
                            m.server_context.insertion = insertion;
                            cx.notify();
                        }
                    }
                }),
            )
            .on_drop(cx.listener(move |m, drag: &ServerDrag, win, cx| {
                if drag.owner == cx.entity_id()
                    && let Some((hover, pos)) = m.server_context.insertion.take()
                    && hover == target
                {
                    m.move_row(&drag.source, &target, pos, win, cx);
                }
                cx.notify();
            }))
    }
}
