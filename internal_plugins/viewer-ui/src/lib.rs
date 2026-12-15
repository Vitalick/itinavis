mod media;
mod text;
use itinavis_viewer::document::{Document, Mode, Rules};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
    },
    *,
};
use itinavis::label;
use itinavis_files::Location;
use itinavis_viewer::{Format, Syntax, Viewer, ViewerPlugin};
use media::Picture;
use std::{
    io,
    sync::{Arc, Weak},
};

// Keep peak decoding memory bounded during rapid selection changes across panes.
static DECODERS: async_lock::Semaphore = async_lock::Semaphore::new(2);

enum Content {
    Idle,
    Request(Location),
    Picture(Picture),
    Loading,
    Ready {
        format: Format,
        body: SharedString,
        truncated: bool,
        fallback: bool,
        document: Option<Result<Document, String>>,
    },
    Error(SharedString),
}

impl Content {
    fn text(preview: itinavis_viewer::Preview, fallback: bool) -> Self {
        Self::Ready {
            fallback,
            document: None,
            format: preview.format,
            body: preview.body.into(),
            truncated: preview.truncated,
        }
    }
}

pub struct ViewChanged(pub itinavis_viewer::document::Kind, pub Mode);
impl EventEmitter<ViewChanged> for PreviewPane {}

pub struct PreviewPane {
    actual_size: bool,
    rules: Rules,
    text: text::State,
    file: Option<Location>,
    release: Option<Subscription>,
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
            actual_size: false,
            rules: Rules::default(),
            text: Default::default(),
            file: None,
            release: None,
            name: SharedString::default(),
            content: Content::Idle,
            load: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn sample(rule: &itinavis_viewer::document::Rule) -> Self {
        let mut pane = Self::new(Arc::new(Viewer::default()));
        let body = rule.kind.sample();
        pane.name = rule.kind.name().into();
        pane.text.mode = rule.mode;
        pane.content = Content::Ready {
            format: Format::Text,
            body: body.into(),
            truncated: false,
            fallback: false,
            document: rule
                .kind
                .available()
                .then(|| Document::parse(rule.kind, body)),
        };
        pane
    }

    pub fn configure(&mut self, rules: Rules) {
        self.rules = rules;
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
        if self.release.is_none() {
            self.release = Some(cx.on_release(|pane, cx| pane.discard(cx)));
        }
        self.actual_size = false;
        self.file = file.clone();
        self.name = SharedString::default();
        if let Some(file) = file {
            self.name = file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into();
            self.read(file, plugin, media::ReadMode::Initial, cx);
        } else {
            self.discard(cx);
            cx.notify();
        }
    }

    fn discard(&mut self, cx: &mut App) {
        self.load = None;
        self.text = Default::default();
        self.scroll = ScrollHandle::new();
        if let Content::Picture(picture) = std::mem::replace(&mut self.content, Content::Idle) {
            cx.drop_image(picture.image, None);
        }
    }

    fn read(
        &mut self,
        file: Location,
        plugin: Option<ViewerPlugin>,
        read_mode: media::ReadMode,
        cx: &mut Context<Self>,
    ) {
        let viewer = self.viewer.clone();
        let rule = self
            .rules
            .choose(&file.path, file.source.is_remote())
            .cloned();
        let mode = rule.as_ref().map_or(Mode::Formatted, |r| r.mode);
        // A named grammar can reparse the whole file. Token offsets apply only
        // to the exact prefix that the helper saw and must never be reused.
        let previous = match (&self.content, read_mode) {
            (
                Content::Ready {
                    format: Format::Syntax(Syntax::Language(id)),
                    ..
                },
                media::ReadMode::Text,
            ) => Some(id.clone()),
            _ => None,
        };
        self.start(
            move |request| {
                let syntax = previous
                    .or_else(|| ViewerPlugin::syntax_for_file(&file.path).map(str::to_owned));
                let mut result = media::load(file, &viewer, plugin, read_mode, || {
                    request.strong_count() > 0
                })?;
                if let Some(rule) = rule
                    && let Content::Ready {
                        format: Format::Text,
                        body,
                        truncated: false,
                        document,
                        ..
                    } = &mut result
                    && document.is_none()
                {
                    *document = Some(Document::parse(rule.kind, body));
                }
                if let Some(id) = syntax
                    && let Content::Ready { format, .. } = &mut result
                    && *format == Format::Text
                {
                    *format = Format::Syntax(Syntax::Language(id));
                }
                Ok(result)
            },
            cx,
        );
        self.text.mode = mode;
    }

    fn start(
        &mut self,
        work: impl FnOnce(Weak<()>) -> io::Result<Content> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.discard(cx);
        self.content = Content::Loading;
        let lifetime = Arc::new(());
        let request = Arc::downgrade(&lifetime);
        let job = cx.background_spawn(async move {
            let _slot = DECODERS.acquire().await;
            if request.strong_count() == 0 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            work(request)
        });
        self.load = Some(cx.spawn(async move |pane, cx| {
            let result = job.await;
            drop(lifetime);
            let _ = pane.update(cx, |pane, cx| {
                pane.content = result.unwrap_or_else(|e| Content::Error(e.to_string().into()));
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn turn(&mut self, offset: i32, cx: &mut Context<Self>) {
        if let Content::Picture(picture) = &self.content
            && let Some(doc) = &picture.document
            && let Some(index) = doc.index.checked_add_signed(offset)
            && index < doc.count
        {
            let data = doc.data.clone();
            self.start(move |_| Ok(media::page(data, index)), cx);
        }
    }

    fn media_view(&self, picture: &Picture, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let zoom_label = if self.actual_size {
            label("preview_fit")
        } else {
            "100%".to_owned()
        };
        let mut controls = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().flex_1().min_w_0().truncate().child(self.name.clone()));
        if let Some(doc) = &picture.document {
            controls = controls
                .child(
                    Button::new("preview-page-back")
                        .small()
                        .ghost()
                        .label("‹")
                        .accessibility_label(label("preview_page_back"))
                        .tooltip(label("preview_page_back"))
                        .disabled(doc.index == 0)
                        .on_click(cx.listener(|p, _, _, cx| p.turn(-1, cx))),
                )
                .child(div().text_xs().whitespace_nowrap().child(format!(
                    "{} / {}",
                    doc.index + 1,
                    doc.count
                )))
                .child(
                    Button::new("preview-page-next")
                        .small()
                        .ghost()
                        .label("›")
                        .accessibility_label(label("preview_page_next"))
                        .tooltip(label("preview_page_next"))
                        .disabled(doc.index + 1 == doc.count)
                        .on_click(cx.listener(|p, _, _, cx| p.turn(1, cx))),
                );
        } else {
            controls = controls.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{} × {}", picture.width, picture.height)),
            );
        }
        controls = controls.child(
            Button::new("preview-scale")
                .small()
                .label(zoom_label)
                .on_click(cx.listener(|pane, _, _, cx| {
                    pane.actual_size = !pane.actual_size;
                    pane.scroll = ScrollHandle::new();
                    cx.notify();
                })),
        );
        let image = img(picture.image.clone()).object_fit(ObjectFit::Contain);
        let canvas = div()
            .id("preview-image")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .bg(cx.theme().muted);
        let canvas = if self.actual_size {
            let scale = window.scale_factor();
            canvas.track_scroll(&self.scroll).overflow_scroll().child(
                image
                    .flex_shrink_0()
                    .w(px(picture.width as f32 / scale))
                    .h(px(picture.height as f32 / scale)),
            )
        } else {
            canvas.overflow_hidden().child(image.size_full())
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_sm()
            .bg(cx.theme().background)
            .child(controls)
            .child(canvas)
            .into_any_element()
    }
}

impl Render for PreviewPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (summary, body) = match &self.content {
            Content::Picture(picture) => return self.media_view(picture, window, cx),
            Content::Ready {
                format: Format::Text | Format::Syntax(_),
                ..
            } => return self.text_view(window, cx),
            Content::Request(file) => {
                let file = file.clone();
                return div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_3()
                    .text_sm()
                    .child(div().truncate().child(self.name.clone()))
                    .child(label("preview_media_remote"))
                    .child(
                        Button::new("preview-download")
                            .label(label("preview_media_load"))
                            .on_click(cx.listener(move |pane, _, _, cx| {
                                pane.read(file.clone(), None, media::ReadMode::Media, cx)
                            })),
                    )
                    .into_any_element();
            }
            Content::Idle => (String::new(), label("pick").into()),
            Content::Loading => (String::new(), label("loading").into()),
            Content::Error(e) => (label("failed"), e.clone()),
            Content::Ready {
                format,
                body,
                truncated,
                fallback,
                ..
            } => {
                let mut summary = match format {
                    Format::Text | Format::Syntax(_) => label("text"),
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
            .into_any_element()
    }
}
