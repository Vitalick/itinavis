mod backdrop;
mod media;
mod text;
use gpui_kit::prelude::FluentBuilder;
use itinavis_ui_components::Button;
use itinavis_viewer::document::{Document, Mode, Rules};
pub use text::highlight_editor;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Selectable, Sizable, button::ButtonVariants,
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

/// The access decision belongs to one load, even if a new selection replaces it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadAccess {
    Automatic,
    Explicit,
}

enum Content {
    Idle,
    Request(media::Pending),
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

fn xml_content(body: SharedString) -> Content {
    Content::Ready {
        format: Format::Syntax(Syntax::Language("xml".into())),
        body,
        truncated: false,
        fallback: false,
        document: None,
    }
}

/// Sent by any real preview, including the gallery and editor. None restores
/// automatic selection of an adjacent source map for this file type.
pub struct ViewChanged(pub String, pub Option<Mode>);
impl Global for ViewChanged {}

/// The parent toolbar needs to refresh when an asynchronous load or a
/// switch between an SVG image and its XML changes the available actions.
pub struct EditabilityChanged;
impl EventEmitter<EditabilityChanged> for PreviewPane {}

#[cfg(windows)]
pub struct AccessDenied(pub std::path::PathBuf);
#[cfg(windows)]
impl EventEmitter<AccessDenied> for PreviewPane {}

pub struct PreviewPane {
    size: Option<u64>,
    approved: bool,
    svg_picture: Option<Picture>,
    background: backdrop::Background,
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
            size: None,
            approved: false,
            svg_picture: None,
            background: Default::default(),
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

    fn remember_mode(&mut self, mode: Option<Mode>, cx: &mut Context<Self>) {
        let Some(file) = &self.file else { return };
        let key = if self.svg_picture.is_some() {
            "svg".to_owned()
        } else {
            let rule = self.rules.choose(&file.path, file.source.is_remote());
            let Some(key) = Rules::mode_key(rule.map(|r| r.kind), &file.path) else {
                return;
            };
            key
        };
        if self.rules.record_mode(&key, mode) {
            cx.set_global(ViewChanged(key, mode));
        }
    }

    fn show_xml(&mut self) -> bool {
        let Content::Picture(picture) = &self.content else {
            return false;
        };
        let Some(xml) = picture.xml.clone() else {
            return false;
        };
        let Content::Picture(picture) = std::mem::replace(&mut self.content, xml_content(xml))
        else {
            unreachable!()
        };
        self.svg_picture = Some(picture);
        self.text = text::State::new(Mode::Source);
        true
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
        self.show_sized(file, plugin, None, cx);
    }

    /// Only an explicit open can request UAC. Moving the cursor or loading
    /// a gallery thumbnail must never cause a privilege prompt.
    pub fn open_selected(
        &mut self,
        file: Option<Location>,
        plugin: Option<ViewerPlugin>,
        size: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        self.show_file(file, plugin, size, ReadAccess::Explicit, cx);
    }

    pub fn show_sized(
        &mut self,
        file: Option<Location>,
        plugin: Option<ViewerPlugin>,
        size: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        self.show_file(file, plugin, size, ReadAccess::Automatic, cx);
    }

    fn show_file(
        &mut self,
        file: Option<Location>,
        plugin: Option<ViewerPlugin>,
        size: Option<u64>,
        access: ReadAccess,
        cx: &mut Context<Self>,
    ) {
        self.size = size;
        self.approved = false;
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
            self.read(file, plugin, media::ReadMode::Initial, access, cx);
        } else {
            let editable = self.can_edit();
            self.discard(cx);
            if editable {
                cx.emit(EditabilityChanged);
            }
            cx.notify();
        }
    }

    fn discard(&mut self, cx: &mut App) {
        if let Some(picture) = self.svg_picture.take() {
            cx.drop_image(picture.image, None);
        }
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
        access: ReadAccess,
        cx: &mut Context<Self>,
    ) {
        let viewer = self.viewer.clone();
        let policy = media::Policy {
            approved: self.approved,
            ..media::Policy::new(self.size, self.rules.download_mib)
        };
        let rule = self
            .rules
            .choose(&file.path, file.source.is_remote())
            .cloned();
        let (state, previous) = if self.approved
            && let Content::Request(request) = &mut self.content
        {
            (std::mem::take(&mut self.text), request.previous.take())
        } else if read_mode == media::ReadMode::Text {
            (
                self.text.reload(),
                text::Previous::capture(&mut self.content),
            )
        } else {
            (self.initial_text(&file.path, rule.as_ref()), None)
        };
        self.start(
            move |request| {
                let path = file.path.clone();
                let mut result = media::load(file, &viewer, plugin, read_mode, policy, || {
                    request.strong_count() > 0
                })?;
                text::prepare(&mut result, &path, rule.map(|r| r.kind), previous);
                Ok(result)
            },
            access,
            cx,
        );
        self.text = state;
    }

    fn start(
        &mut self,
        work: impl FnOnce(Weak<()>) -> io::Result<Content> + Send + 'static,
        _access: ReadAccess,
        cx: &mut Context<Self>,
    ) {
        if self.release.is_none() {
            self.release = Some(cx.on_release(|pane, cx| pane.discard(cx)));
        }
        let editable = self.can_edit();
        self.discard(cx);
        if editable {
            cx.emit(EditabilityChanged);
        }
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
                #[cfg(windows)]
                if _access == ReadAccess::Explicit
                    && let Err(e) = &result
                    && let Some(file) = pane.file.clone()
                    && file.local_access_denied(e)
                {
                    cx.emit(AccessDenied(file.path));
                }
                pane.content = result.unwrap_or_else(|e| Content::Error(e.to_string().into()));
                if pane.file.is_some() && pane.rules.last_mode("svg") == Some(Mode::Source) {
                    pane.show_xml();
                }
                pane.autoload_map(cx);
                if pane.can_edit() {
                    cx.emit(EditabilityChanged);
                }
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
            self.start(
                move |_| Ok(media::page(data, index)),
                ReadAccess::Automatic,
                cx,
            );
        }
    }

    fn media_view(&self, picture: &Picture, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let zoom_label = if self.actual_size {
            label("viewer.fit")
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
                        .accessibility_label(label("viewer.page_back"))
                        .tooltip(label("viewer.page_back"))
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
                        .accessibility_label(label("viewer.page_next"))
                        .tooltip(label("viewer.page_next"))
                        .disabled(doc.index + 1 == doc.count)
                        .on_click(cx.listener(|p, _, _, cx| p.turn(1, cx))),
                );
        } else {
            if let Some(format) = picture.format {
                let kind = format!("{format:?}").to_ascii_uppercase();
                let mut detail = div().text_xs().whitespace_nowrap();
                if let Some(ext) = media::mismatched_extension(format, &self.name) {
                    detail = detail.text_color(cx.theme().warning).child(
                        label("viewer.image_format_mismatch")
                            .replace("{format}", &kind)
                            .replace("{ext}", ext),
                    );
                } else {
                    detail = detail.text_color(cx.theme().muted_foreground).child(kind);
                }
                controls = controls.child(detail);
            }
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
        if picture.xml.is_some() {
            controls = controls.child(Button::new("svg-xml").small().label("XML").on_click(
                cx.listener(|pane, _, _, cx| {
                    if pane.show_xml() {
                        pane.remember_mode(Some(Mode::Source), cx);
                        cx.emit(EditabilityChanged);
                        cx.notify();
                    }
                }),
            ));
        }
        if picture.transparent {
            controls = controls.flex_wrap().child(self.background_controls(cx));
        }
        let image = img(picture.image.clone()).object_fit(ObjectFit::Contain);
        let canvas = div()
            .id("preview-image")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .bg(cx.theme().muted);
        let backdrop = || picture.transparent.then(|| self.background.paint());
        let canvas = if self.actual_size {
            // SVG dimensions are CSS pixels. Raster files use physical pixels.
            let scale = if picture.xml.is_some() {
                1.
            } else {
                window.scale_factor()
            };
            canvas.track_scroll(&self.scroll).overflow_scroll().child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .children(backdrop())
                    .child(image.size_full())
                    .w(px(picture.width as f32 / scale))
                    .h(px(picture.height as f32 / scale)),
            )
        } else {
            canvas
                .overflow_hidden()
                .children(backdrop())
                .child(image.size_full())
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
        if matches!(&self.content,Content::Picture(p) if p.transparent) {
            self.prepare_picker(window, cx);
        }
        if self.svg_picture.is_some() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div().p_1().child(
                        Button::new("svg-image")
                            .small()
                            .label(label("viewer.background.image"))
                            .on_click(cx.listener(|pane, _, _, cx| {
                                pane.remember_mode(Some(Mode::Formatted), cx);
                                if let Some(picture) = pane.svg_picture.take() {
                                    pane.content = Content::Picture(picture);
                                    pane.text = Default::default();
                                    cx.emit(EditabilityChanged);
                                    cx.notify();
                                }
                            })),
                    ),
                )
                .child(div().flex_1().min_h_0().child(self.text_view(window, cx)))
                .into_any_element();
        }
        let (summary, body) = match &self.content {
            Content::Picture(picture) => return self.media_view(picture, window, cx),
            Content::Ready {
                format: Format::Text | Format::Syntax(_),
                ..
            } => return self.text_view(window, cx),
            Content::Request(_) => {
                return div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_3()
                    .text_sm()
                    .child(div().truncate().child(self.name.clone()))
                    .child(
                        label("viewer.media.remote").replace(
                            "{limit}",
                            &self
                                .rules
                                .size_units
                                .format(u64::from(self.rules.download_mib.clamp(1, 256)) << 20),
                        ),
                    )
                    .when_some(self.size, |d, size| {
                        d.child(format!(
                            "{} · {size} {}",
                            self.rules.size_units.format(size),
                            label("units.byte")
                        ))
                    })
                    .child(
                        Button::new("preview-download")
                            .label(label("viewer.media.load"))
                            .on_click(cx.listener(|pane, _, _, cx| {
                                if let Content::Request(request) = &pane.content {
                                    pane.approved = true;
                                    pane.read(
                                        request.file.clone(),
                                        request.plugin.clone(),
                                        request.mode,
                                        ReadAccess::Explicit,
                                        cx,
                                    );
                                }
                            })),
                    )
                    .child(
                        Button::new("preview-cancel")
                            .label(label("common.cancel"))
                            .on_click(cx.listener(|pane, _, _, cx| {
                                pane.discard(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element();
            }
            Content::Idle => (String::new(), label("viewer.pick").into()),
            Content::Loading => (String::new(), label("status.loading").into()),
            Content::Error(e) => (label("status.failed"), e.clone()),
            Content::Ready {
                format,
                body,
                truncated,
                fallback,
                ..
            } => {
                let mut summary = match format {
                    Format::Text | Format::Syntax(_) => label("viewer.text"),
                    Format::Hex => label("viewer.hex"),
                    Format::Custom(name) => name.clone(),
                };
                if *fallback {
                    summary.push_str(" · ");
                    summary.push_str(&label("viewer.fallback"));
                }
                if *truncated {
                    summary.push_str(" · ");
                    summary.push_str(&label("viewer.limit"));
                }
                let body = if body.is_empty() {
                    label("viewer.empty").into()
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
