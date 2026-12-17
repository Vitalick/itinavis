use super::*;
use crate::startup::FolderMode;

impl Workspace {
    pub(super) fn startup_fields(&self, win: &mut Window, cx: &mut App) -> [Entity<InputState>; 2] {
        let visible = self.layout.panes();
        std::array::from_fn(|i| {
            let saved = &self.settings.startup_folders.paths[i];
            let path = if saved.is_absolute() {
                saved
            } else {
                visible
                    .get(i)
                    .and_then(|id| self.groups.get(id))
                    .and_then(|group| self.files.get(&group.active))
                    .filter(|s| !s.terminal_tab && s.resume.is_none() && s.attempt.is_none())
                    .map(|s| s.pane.read(cx).folder())
                    .filter(|f| !f.source.is_remote())
                    .map_or(&self.local.path, |f| &f.path)
            };
            let value = path.to_str().unwrap_or_default().to_owned();
            cx.new(|cx| InputState::new(win, cx).default_value(value))
        })
    }
}

impl Preferences {
    pub(super) fn opening_fields(&self, cx: &Context<Self>) -> Vec<Field> {
        use FolderMode::*;
        let mode = self.draft.opening();
        let mut fields = vec![
            self.choice(
                "startup.open",
                [
                    ("settings.layout", None),
                    ("startup.here", Some(Current)),
                    ("startup.single", Some(Single)),
                    ("startup.pair", Some(Pair)),
                    ("startup.home", Some(Home)),
                ],
                mode,
                |p, v| {
                    p.draft.select_opening(v);
                    p.error = None;
                },
                cx,
            )
            .hint(
                match mode {
                    None => "settings.layout_hint",
                    Some(Home) => "startup.home_hint",
                    _ => "startup.path_hint",
                },
                cx,
            ),
        ];
        match mode {
            Some(Single) => fields.push(self.folder_field(0, "startup.folder", cx)),
            Some(Pair) => {
                fields.push(self.folder_field(0, "startup.left", cx));
                fields.push(self.folder_field(1, "startup.right", cx));
            }
            _ => {}
        }
        fields
    }

    fn folder_field(&self, i: usize, title: &'static str, cx: &Context<Self>) -> Field {
        Field::new(
            title,
            div().flex().flex_col().gap_1().child(label(title)).child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&self.startup_paths[i])
                                .id(("startup-path", i))
                                .aria_label(label(title))
                                .cleanable(true),
                        ),
                    )
                    .child(
                        Button::new(("startup-browse", i))
                            .icon(assets::IconName::FolderOpen)
                            .label(label("startup.choose_folder"))
                            .on_click(
                                cx.listener(move |p, _, win, cx| p.browse_start_path(i, win, cx)),
                            ),
                    ),
            ),
        )
    }

    fn browse_start_path(&self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(startup::folder_prompt());
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(result) = selection.await else { return };
            let _ = owner.update_in(cx, |p, win, cx| {
                match result {
                    Ok(Some(paths)) => {
                        if let Some(value) = paths.first().and_then(|path| path.to_str()) {
                            p.startup_paths[i]
                                .update(cx, |field, cx| field.set_value(value.to_owned(), win, cx));
                            p.error = None;
                        } else {
                            p.error = Some(label("startup.invalid_folder"));
                        }
                    }
                    Err(e) => p.error = Some(e.to_string()),
                    Ok(None) => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn save_startup_paths(&mut self, cx: &mut Context<Self>) -> bool {
        let count = match self.draft.opening() {
            Some(FolderMode::Single) => 1,
            Some(FolderMode::Pair) => 2,
            _ => return true,
        };
        for i in 0..count {
            let text = self.startup_paths[i].read(cx).value();
            let text = text.trim().trim_matches('"');
            let path = PathBuf::from(text);
            if !path.is_absolute() || text.contains(['\n', '\r', '\0']) {
                self.error = Some(label("startup.invalid_folder"));
                cx.notify();
                return false;
            }
            self.draft.startup_folders.paths[i] = path;
        }
        true
    }
}
