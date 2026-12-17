//! A launch page never allocates a background file or terminal tab.
use crate::*;
use gpui_kit::{
    assets::IconName as Glyph,
    component::{Icon, scroll::ScrollableElement},
};
use itinavis_config::bookmarks::{Bookmark, Owner, load_bookmarks};
use itinavis_plugins::{Plugin, enabled};

#[derive(Default)]
pub(crate) struct StartPage {
    places: Vec<(&'static str, PathBuf)>,
    favorites: Vec<Bookmark>,
    error: Option<String>,
}

impl Workspace {
    pub(crate) fn show_start_page(&mut self, cx: &mut Context<Self>) {
        if !enabled(Plugin::Files) {
            self.start_page = None;
            cx.notify();
            return;
        }
        self.start_page = Some(StartPage::default());
        let file = settings::config_file("bookmarks.json");
        let load = cx.background_spawn(async move {
            let places = itinavis_files_ui::system_places();
            let bookmarks = file.and_then(|path| load_bookmarks(&path, &Owner::Local));
            StartPage {
                places,
                error: bookmarks.as_ref().err().map(|e| e.to_string()),
                favorites: bookmarks.unwrap_or_default(),
            }
        });
        cx.spawn(async move |owner, cx| {
            let page = load.await;
            let _ = owner.update(cx, |w, cx| {
                if w.start_page.is_some() && w.files.is_empty() {
                    w.start_page = Some(page);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn pick_start_folder(&self, win: &mut Window, cx: &mut Context<Self>) {
        if !enabled(Plugin::Files) {
            return;
        }
        let selection = cx.prompt_for_paths(super::folder_prompt());
        cx.spawn_in(win, async move |w, cx| {
            let Ok(result) = selection.await else { return };
            let _ = w.update_in(cx, |w, win, cx| match result {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.into_iter().next() {
                        w.first_tab(w.local.at(path), win, cx);
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    w.notice = Some(e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn start_content(
        &self,
        page: &StartPage,
        actions: Div,
        win: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let compact = win.viewport_size().width < win.rem_size() * 50.;
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let heading = |key| {
            div()
                .px_2()
                .py_1()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(muted)
                .child(label(key))
        };
        let link =
            |id, name: String, path: PathBuf| {
                Button::new(id)
                    .w_full()
                    .ghost()
                    .justify_start()
                    .accessibility_label(name.clone())
                    .tooltip(path.display().to_string())
                    .child(itinavis_files_ui::FileIcon::local_folder(&path))
                    .child(div().min_w_0().flex_1().truncate().child(name))
                    .on_click(cx.listener(move |w, _, win, cx| {
                        w.first_tab(w.local.at(path.clone()), win, cx)
                    }))
            };
        let places = div()
            .flex()
            .flex_col()
            .gap_1()
            .pr_2()
            .when(!page.favorites.is_empty(), |d| {
                d.child(heading("bookmarks.title"))
            })
            .children(page.favorites.iter().enumerate().map(|(index, b)| {
                let path = PathBuf::from(&b.path);
                let name = match (b.name.is_empty(), b.group.is_empty()) {
                    (true, _) => b.path.clone(),
                    (_, true) => b.name.clone(),
                    _ => format!("{} · {}", b.group, b.name),
                };
                link(("start-favorite", index), name, path)
            }))
            .child(heading("startup.locations").when(!page.favorites.is_empty(), |d| d.pt_3()))
            .child(link(
                ("start-location", 0usize),
                label("startup.here"),
                self.local.path.clone(),
            ))
            .children(page.places.iter().enumerate().map(|(index, (key, path))| {
                link(("start-location", index + 1), label(key), path.clone())
            }))
            .when_some(page.error.clone(), |d, error| {
                d.child(div().text_sm().text_color(theme.danger).child(error))
            });
        div()
            .id("start-page")
            .test_support()
            .w_full()
            .h_full()
            .max_w(rems(52.))
            .max_h(rems(31.))
            .flex()
            .items_center()
            .gap_8()
            .when(compact, |d| d.gap_4())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .flex_1()
                    .min_w_0()
                    .max_h_full()
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(Glyph::PanelsTopLeft)
                                    .large()
                                    .text_color(theme.primary),
                            )
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Itinavis"),
                            ),
                    )
                    .child(
                        Button::new("start-browse")
                            .w_full()
                            .h_9()
                            .primary()
                            .icon(Glyph::FolderOpen)
                            .label(label("files.open.path"))
                            .tooltip(itinavis::shortcut("Ctrl+O"))
                            .on_click(cx.listener(|w, _, win, cx| w.pick_start_folder(win, cx))),
                    )
                    .child(actions)
                    .child(
                        Button::new("start-settings")
                            .ghost()
                            .w_full()
                            .icon(Glyph::Settings)
                            .label(label("startup.preferences"))
                            .on_click(cx.listener(|w, _, win, cx| w.startup_settings(win, cx))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(label("window.drop_tab")),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .rounded_lg()
                    .p_3()
                    .bg(theme.background.opacity(0.68))
                    .border_1()
                    .border_color(theme.border.opacity(0.7))
                    .child(div().size_full().overflow_y_scrollbar().child(places)),
            )
    }
}
