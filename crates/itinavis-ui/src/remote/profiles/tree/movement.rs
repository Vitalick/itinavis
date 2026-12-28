use super::*;
use sidebar_tree::DropPosition;

struct ServerDrag {
    source: Target,
    owner: EntityId,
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

    pub(super) fn draggable(
        &self,
        row: Stateful<Div>,
        target: Target,
        name: String,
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
        let owner = cx.weak_entity();
        row.relative()
            .when_some(indicator, |row, pos| {
                row.child(pos.indicator(cx).id("server-drop-target").test_support())
            })
            .on_drag(
                ServerDrag {
                    source: target.clone(),
                    owner: cx.entity_id(),
                },
                move |_, _, _, cx| {
                    let _ = owner.update(cx, |m, cx| {
                        m.server_context.insertion = None;
                        m.server_context.pending_rename = None;
                        cx.notify();
                    });
                    cx.new(|_| DragLabel(name.clone()))
                },
            )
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
