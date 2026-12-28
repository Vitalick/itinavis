use super::*;
use sidebar_tree::DropPosition;

struct CommandDrag {
    source: String,
    owner: EntityId,
}

struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_sm()
            .px_2()
            .bg(cx.theme().popover)
            .text_sm()
            .child(self.0.clone())
    }
}

impl Library {
    pub(super) fn draggable(
        &self,
        row: Stateful<Div>,
        path: &str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let owner = cx.weak_entity();
        let indicator = self
            .insertion
            .as_ref()
            .filter(|(item, _)| item == path && cx.has_active_drag())
            .map(|(_, pos)| *pos);
        let target = path.to_owned();
        let hover = target.clone();
        row.relative()
            .when_some(indicator, |row, pos| {
                row.child(pos.indicator(cx).id("command-drop-target").test_support())
            })
            .on_drag(
                CommandDrag {
                    source: path.to_owned(),
                    owner: cx.entity_id(),
                },
                move |drag, _, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        s.pending_rename = None;
                        s.insertion = None;
                        cx.notify();
                    });
                    cx.new(|_| DragLabel(catalog::caption(&drag.source).to_owned()))
                },
            )
            .on_drag_move(
                cx.listener(move |s, event: &DragMoveEvent<CommandDrag>, _, cx| {
                    let drag = event.drag(cx);
                    let pointer = event.event.position;
                    if !event.bounds.contains(&pointer) {
                        if s.insertion.as_ref().is_some_and(|(key, _)| key == &hover) {
                            s.insertion = None;
                            cx.notify();
                        }
                        return;
                    }
                    let pos = DropPosition::at(event.bounds, pointer.y, hover.ends_with('/'));
                    let insertion = (drag.owner == cx.entity_id()
                        && catalog::destination(&drag.source, &hover, pos).is_some())
                    .then(|| (hover.clone(), pos));
                    if s.insertion != insertion {
                        s.insertion = insertion;
                        cx.notify();
                    }
                }),
            )
            .on_drop(cx.listener(move |s, drag: &CommandDrag, win, cx| {
                if drag.owner == cx.entity_id()
                    && let Some((hover, pos)) = s.insertion.take()
                    && hover == target
                {
                    match s.saved.move_to(&drag.source, &target, pos) {
                        Ok(change) => s.commit_tree(change, win, cx),
                        Err(error) => s.status = Some(error),
                    }
                }
                cx.notify();
            }))
    }
}
