mod backdrop;
mod media;
mod preview_pane;
pub mod search_bar;
mod text;
use gpui_kit::prelude::FluentBuilder;
use itinavis_ui_components::Button;
use itinavis_viewer::document::{Document, Mode, Rules};
pub use text::{SearchRegion, highlight_editor, search_language, search_regions};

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

pub struct AccessDenied(pub std::path::PathBuf);
impl EventEmitter<AccessDenied> for PreviewPane {}

pub struct PreviewPane {
    size: Option<u64>,
    download_approved: bool,
    svg_picture: Option<Picture>,
    background: backdrop::Background,
    show_actual_size: bool,
    rules: Rules,
    text: text::TextPreview,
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
            download_approved: false,
            svg_picture: None,
            background: Default::default(),
            show_actual_size: false,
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
        self.text = text::TextPreview::new(Mode::Source);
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
        self.download_approved = false;
        self.show_actual_size = false;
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
            download_approved: self.download_approved,
            ..media::Policy::new(self.size, self.rules.download_mib)
        };
        let rule = self
            .rules
            .choose(&file.path, file.source.is_remote())
            .cloned();
        let (state, previous) = if self.download_approved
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
        access: ReadAccess,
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
                if access == ReadAccess::Explicit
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
}
