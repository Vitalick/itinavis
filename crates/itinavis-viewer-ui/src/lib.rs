use gpui_kit::{
    component::{ActiveTheme, Icon, IconName, Sizable},
    *,
};
use itinavis::label;
use itinavis_files::Location;
use itinavis_viewer::{Format, Preview, Viewer};
use std::sync::Arc;

enum Content {
    Idle,
    Loading,
    Ready(Preview),
    Error(String),
}

pub struct PreviewPane {
    viewer: Arc<Viewer>,
    name: String,
    content: Content,
    load: Option<Task<()>>,
    scroll: ScrollHandle,
}

impl PreviewPane {
    pub fn new(viewer: Arc<Viewer>) -> Self {
        Self {
            viewer,
            name: String::new(),
            content: Content::Idle,
            load: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn show(&mut self, file: Option<Location>, cx: &mut Context<Self>) {
        self.load = None;
        self.scroll = ScrollHandle::new();
        self.name.clear();
        self.content = Content::Idle;
        if let Some(file) = file {
            self.name = file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.content = Content::Loading;
            let viewer = self.viewer.clone();
            let job = cx.background_spawn(async move {
                viewer.read(&file.path, file.source.open(&file.path)?)
            });
            self.load = Some(cx.spawn(async move |pane, cx| {
                let result = job.await;
                let _ = pane.update(cx, |pane, cx| {
                    pane.content = match result {
                        Ok(preview) => Content::Ready(preview),
                        Err(e) => Content::Error(e.to_string()),
                    };
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }
}

impl Render for PreviewPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (summary, body) = match &self.content {
            Content::Idle => (String::new(), label("pick")),
            Content::Loading => (String::new(), label("loading")),
            Content::Error(e) => (label("failed"), e.clone()),
            Content::Ready(p) => {
                let mut format = match &p.format {
                    Format::Text => label("text"),
                    Format::Hex => label("hex"),
                    Format::Custom(name) => name.clone(),
                };
                if p.truncated {
                    format.push_str(" · ");
                    format.push_str(&label("limit"));
                }
                let body = if p.body.is_empty() {
                    label("emptyfile")
                } else {
                    p.body.clone()
                };
                (format, body)
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_sm()
            .bg(cx.theme().background)
            .child(
                div()
                    .h(px(42.))
                    .flex_shrink_0()
                    .px_3()
                    .gap_2()
                    .flex()
                    .items_center()
                    .child(Icon::new(IconName::Eye).small().text_color(cx.theme().link))
                    .child(div().flex_1().min_w_0().truncate().child(self.name.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary),
                    ),
            )
            .child(
                div()
                    .id("preview-body")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .p_3()
                    .font_family("monospace")
                    .whitespace_nowrap()
                    .child(body),
            )
    }
}
