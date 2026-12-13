use gpui_kit::{
    component::{ActiveTheme, Icon, IconName, Sizable},
    *,
};
use itinavis::label;
use itinavis_files::Location;
use itinavis_viewer::{Format, Viewer, ViewerPlugin};
use std::{
    io::{self, Read},
    sync::Arc,
};

enum Content {
    Idle,
    Loading,
    Ready {
        format: Format,
        body: SharedString,
        truncated: bool,
        fallback: bool,
    },
    Error(SharedString),
}

pub struct PreviewPane {
    viewer: Arc<Viewer>,
    name: SharedString,
    content: Content,
    load: Option<Task<()>>,
    scroll: ScrollHandle,
}

impl PreviewPane {
    pub fn new(viewer: Arc<Viewer>) -> Self {
        Self {
            viewer,
            name: SharedString::default(),
            content: Content::Idle,
            load: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn show(&mut self, file: Option<Location>, cx: &mut Context<Self>) {
        self.show_with(file, None, cx);
    }

    /// The explicit plugin applies only to this request. Moving the cursor uses the built-in viewer.
    pub fn show_with(
        &mut self,
        file: Option<Location>,
        plugin: Option<ViewerPlugin>,
        cx: &mut Context<Self>,
    ) {
        self.load = None;
        self.scroll = ScrollHandle::new();
        self.name = SharedString::default();
        self.content = Content::Idle;
        if let Some(file) = file {
            self.name = file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into();
            self.content = Content::Loading;
            let viewer = self.viewer.clone();
            let lifetime = Arc::new(());
            let request = Arc::downgrade(&lifetime);
            let job = cx.background_spawn(async move {
                let input = file
                    .source
                    .preview(&file.path, itinavis_viewer::PREVIEW_LIMIT as u64 + 1)?;
                let Some(plugin) = plugin else {
                    return viewer
                        .read(&file.path, input)
                        .map(|preview| (preview, false));
                };
                let mut bytes = Vec::new();
                input
                    .take(itinavis_viewer::PREVIEW_LIMIT as u64 + 1)
                    .read_to_end(&mut bytes)?;
                let active = || request.strong_count() > 0;
                match plugin.preview_while(bytes.as_slice(), active) {
                    Ok(preview) => Ok((preview, false)),
                    Err(_) if active() => viewer
                        .read(&file.path, bytes.as_slice())
                        .map(|preview| (preview, true)),
                    Err(_) => Err(io::ErrorKind::Interrupted.into()),
                }
            });
            self.load = Some(cx.spawn(async move |pane, cx| {
                let result = job.await;
                drop(lifetime);
                let _ = pane.update(cx, |pane, cx| {
                    pane.content = match result {
                        Ok((preview, fallback)) => Content::Ready {
                            fallback,
                            format: preview.format,
                            body: preview.body.into(),
                            truncated: preview.truncated,
                        },
                        Err(e) => Content::Error(e.to_string().into()),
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
            Content::Idle => (String::new(), label("pick").into()),
            Content::Loading => (String::new(), label("loading").into()),
            Content::Error(e) => (label("failed"), e.clone()),
            Content::Ready {
                format,
                body,
                truncated,
                fallback,
            } => {
                let mut summary = match format {
                    Format::Text => label("text"),
                    Format::Hex => label("hex"),
                    Format::Custom(name) => name.clone(),
                };
                if *fallback {
                    summary.push_str(" · ");
                    summary.push_str(&label("preview_fallback"));
                }
                if *truncated {
                    summary.push_str(" · ");
                    summary.push_str(&label("limit"));
                }
                let body = if body.is_empty() {
                    label("emptyfile").into()
                } else {
                    body.clone()
                };
                (summary, body)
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
