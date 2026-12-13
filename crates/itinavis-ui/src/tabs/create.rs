//! A new view has two independent choices: its contents and its placement.
use super::*;

#[derive(Clone, Copy)]
enum Content {
    Files,
    Drives,
    LocalShell,
    Sftp,
    Ssh,
    Servers,
}

impl Workspace {
    pub(crate) fn choose_tab(
        &mut self,
        id: TabId,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let source = slot.pane.entity_id();
        let owner = cx.weak_entity();
        let mut choices = vec![
            (Content::Files, "new_files"),
            (Content::Drives, "all_drives"),
            (Content::LocalShell, "new_shell"),
        ];
        if !self.locked(id, cx) && slot.session.as_ref().is_some_and(|s| s.has_terminal()) {
            choices.extend([(Content::Sftp, "new_sftp"), (Content::Ssh, "new_ssh")]);
        }
        choices.push((Content::Servers, "ssh_servers"));
        win.open_dialog(cx, move |dialog, win, _| {
            let open = |what, axis| {
                let owner = owner.clone();
                move |_: &ClickEvent, win: &mut Window, cx: &mut App| {
                    let owner = owner.clone();
                    win.close_dialog(cx);
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            if w.files
                                .get(&id)
                                .is_some_and(|s| s.pane.entity_id() == source)
                            {
                                w.create_view(id, what, axis, win, cx);
                            }
                        });
                    });
                }
            };
            let mut rows = div().flex().flex_col().gap_2().text_sm();
            for &(what, key) in &choices {
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().flex_1().min_w_0().truncate().child(label(key)));
                for (i, (axis, caption)) in [
                    (None, "new_tab_here"),
                    (Some(SplitAxis::Columns), "new_right"),
                    (Some(SplitAxis::Rows), "new_below"),
                ]
                .into_iter()
                .enumerate()
                {
                    if split.is_none() || axis == split {
                        row = row.child(
                            Button::new((key, i))
                                .small()
                                .min_w(win.rem_size() * 5.)
                                .label(label(caption))
                                .accessibility_label(format!("{} · {}", label(key), label(caption)))
                                .on_click(open(what, axis)),
                        );
                    }
                }
                rows = rows.child(row);
            }
            dialog
                .title(label(match split {
                    None => "tab_new",
                    Some(SplitAxis::Columns) => "columns",
                    Some(SplitAxis::Rows) => "rows",
                }))
                .width((win.rem_size() * 34.).min(win.viewport_size().width - px(32.)))
                .child(rows)
        });
    }

    fn create_view(
        &mut self,
        id: TabId,
        what: Content,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match what {
            Content::LocalShell => self.new_local_shell(id, split, win, cx),
            Content::Servers => self.choose_server_at(id, split, win, cx),
            Content::Sftp | Content::Ssh => {
                self.open_channel(id, matches!(what, Content::Ssh), split, win, cx)
            }
            Content::Files | Content::Drives => {
                let folder = std::iter::once(id)
                    .chain(
                        self.recent
                            .iter()
                            .rev()
                            .copied()
                            .filter(|tab| self.files.contains_key(tab)),
                    )
                    .chain(self.files.keys().copied().rev())
                    .find_map(|tab| {
                        let slot = &self.files[&tab];
                        let pane = slot.pane.read(cx);
                        (slot.session.is_none()
                            && slot.attempt.is_none()
                            && slot.resume.is_none()
                            && !slot.terminal_tab
                            && !pane.folder().source.is_remote())
                        .then(|| pane.folder().clone())
                    })
                    .unwrap_or_else(|| self.local.clone());
                if let Some(axis) = split {
                    self.dismiss_preview();
                    self.solo = false;
                    self.expanded = false;
                    let new_id = self.split_leaf(id, axis);
                    self.add_files(new_id, folder, win, cx);
                    self.select_tab(new_id, win, cx);
                } else {
                    self.create_tab(id, Some(folder), win, cx);
                }
                if matches!(what, Content::Drives) {
                    self.update_pane(cx, FilePane::show_computer);
                }
            }
        }
    }

    // Keep rapid duplication from the keyboard for ordinary local folders.
    pub(crate) fn keyboard_tab(
        &mut self,
        command: menus::Item,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = &self.files[&self.active];
        let p = slot.pane.read(cx);
        if slot.session.is_none()
            && slot.attempt.is_none()
            && slot.resume.is_none()
            && !slot.terminal_tab
            && !p.is_computer()
            && !p.folder().source.is_remote()
        {
            if command == menus::Item::New {
                self.create_tab(self.active, None, win, cx);
            } else {
                self.split(SplitAxis::Columns, win, cx);
            }
        } else {
            self.perform(command, win, cx);
        }
    }
}
