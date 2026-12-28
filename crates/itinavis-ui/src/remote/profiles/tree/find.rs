use super::*;

#[derive(Clone, Copy)]
pub(super) struct Fields {
    name: bool,
    host: bool,
    description: bool,
    folder: bool,
    case: bool,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            name: true,
            host: true,
            description: true,
            folder: true,
            case: false,
        }
    }
}

impl Fields {
    fn matches(self, row: &Row<'_>, query: &str) -> bool {
        let contains = |s: &str| {
            if self.case {
                s.contains(query)
            } else {
                s.to_lowercase().contains(query)
            }
        };
        match row {
            Row::Group(path, _) => self.folder && contains(path.rsplit('/').next().unwrap_or(path)),
            Row::Server(profile, _) => {
                self.name && contains(&profile.name)
                    || self.host
                        && match &profile.storage {
                            None => contains(&profile.host),
                            Some(Storage::S3 { settings, .. }) => {
                                contains(&settings.endpoint) || contains(&settings.bucket)
                            }
                            Some(storage) => contains(&storage.title()),
                        }
                    || self.description
                        && profile.prefs.description.as_deref().is_some_and(contains)
            }
        }
    }
}

impl Manager {
    pub(super) fn find_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let (initial, fields) = self
            .server_context
            .find
            .clone()
            .unwrap_or_else(|| (text(&self.search, cx), Fields::default()));
        let field = rename::selected_input(initial, win, cx);
        let options = cx.new(|_| fields);
        let invalid = cx.new(|_| false);
        let owner = cx.weak_entity();
        let focus = field.clone();
        win.on_next_frame(move |win, cx| {
            focus.update(cx, |field, cx| {
                field.focus(win, cx);
                field.select_all(win, cx);
            })
        });
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let field = field.clone();
            let owner = owner.clone();
            let options = options.clone();
            let invalid = invalid.clone();
            let check = |id: &'static str, flag: fn(&mut Fields) -> &mut bool| {
                let options = options.clone();
                let mut fields = *options.read(cx);
                Checkbox::new(id)
                    .label(label(id))
                    .checked(*flag(&mut fields))
                    .on_change(move |on, win, cx| {
                        options.update(cx, |fields, _| *flag(fields) = *on);
                        win.refresh();
                    })
            };
            dialog
                .confirm()
                .title(label("server.find.title"))
                .footer(buttons("common.find"))
                .child(label("server.find.query"))
                .child(
                    Input::new(&field)
                        .id("server-find")
                        .aria_label(label("server.find.query")),
                )
                .child(check("server.find.name", |f| &mut f.name))
                .child(check("server.find.host", |f| &mut f.host))
                .child(check("server.description", |f| &mut f.description))
                .child(check("server.find.folder", |f| &mut f.folder))
                .child(check("server.find.case", |f| &mut f.case))
                .when(*invalid.read(cx), |d| {
                    d.child(
                        div()
                            .text_color(cx.theme().danger)
                            .child(label("server.find.invalid")),
                    )
                })
                .on_ok(move |_, win, cx| {
                    let fields = *options.read(cx);
                    let term = text(&field, cx);
                    if term.is_empty()
                        || !(fields.name || fields.host || fields.description || fields.folder)
                    {
                        invalid.update(cx, |v, _| *v = true);
                        win.refresh();
                        return false;
                    }
                    let _ = owner.update(cx, |m, cx| {
                        m.server_context.find = Some((term, fields));
                        m.find_next(win, cx);
                    });
                    true
                })
        });
    }

    pub(super) fn find_next(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some((term, fields)) = &self.server_context.find else {
            self.find_dialog(win, cx);
            return;
        };
        let term = if fields.case {
            term.clone()
        } else {
            term.to_lowercase()
        };
        let store = self.store.read(cx);
        let mut rows = Vec::new();
        self.branches("", 0, "", true, &mut rows, store);
        let start = rows
            .iter()
            .position(|row| match row {
                Row::Server(p, _) => store.cursor == Some(p.id),
                Row::Group(path, _) => store.group_cursor.as_deref() == Some(*path),
            })
            .map_or(0, |i| i + 1);
        let Some(found) = rows[start..]
            .iter()
            .chain(&rows[..start])
            .find(|row| fields.matches(row, &term))
        else {
            self.error = Some("server.find.missing");
            cx.notify();
            return;
        };
        let target = found.target();
        let mut parents = match found {
            Row::Group(path, _) => movement::parent(path),
            Row::Server(p, _) => &p.group,
        };
        let mut reveal = Vec::new();
        while !parents.is_empty() {
            reveal.push(parents.to_owned());
            parents = movement::parent(parents);
        }
        self.filter = Filter::All;
        self.error = None;
        self.selected = match target {
            Target::Profile(id) => Some(id),
            _ => None,
        };
        for path in &reveal {
            self.collapsed_search_groups.remove(path);
        }
        self.store.update(cx, |s, cx| {
            s.checked.clear();
            s.checked_groups.clear();
            s.cursor = self.selected;
            s.group_cursor = match &target {
                Target::Group(path) => Some(path.clone()),
                _ => None,
            };
            let previous = s.expanded.len();
            s.expanded.extend(reveal);
            if previous != s.expanded.len() {
                s.save_tree(cx);
            }
            cx.notify();
        });
        // Keep the quick filter when the result is already part of that view.
        let locate = |query: &str, cx: &App| {
            self.catalog_rows(query, self.store.read(cx))
                .iter()
                .position(|r| r.target() == target)
        };
        let visible = locate(&text(&self.search, cx).to_lowercase(), cx);
        let index = visible.or_else(|| {
            self.search.update(cx, |f, cx| f.set_value("", win, cx));
            locate("", cx)
        });
        if let Some(ix) = index {
            self.server_context.scroll.scroll_to_item(ix);
        }
        let focus = self.tree_focus.clone();
        win.defer(cx, move |win, cx| focus.focus(win, cx));
        cx.notify();
    }
}
