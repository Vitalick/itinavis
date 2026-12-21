//! Resolve only visible objects. The UI never waits for the desktop shell.
//! One worker and one bounded cache serve all windows and all file designs.
use super::*;
use crate::icon_options::shortcut;
use hashlink::LinkedHashMap;
use itinavis_files::drives::DriveKind;
use std::{cell::RefCell, collections::HashMap, ffi::OsString, time::Instant};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum IconKey {
    Local(PathBuf, bool),
    #[cfg(windows)]
    Network(PathBuf),
    Folder,
    File(OsString),
}

impl IconKey {
    fn by_type(path: &Path, folder: bool) -> Self {
        if folder {
            return Self::Folder;
        }
        let suffix = path.extension().filter(|value| {
            value.len() <= 128 && !value.to_string_lossy().contains(['/', '\\', ':', '\0'])
        });
        Self::File(suffix.unwrap_or_default().to_ascii_lowercase())
    }

    fn from_path(path: &Path, folder: bool, local: bool) -> Self {
        if !local || !path.is_absolute() {
            return Self::by_type(path, folder);
        }
        #[cfg(target_os = "linux")]
        if !folder
            && !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"))
        {
            return Self::by_type(path, false);
        }
        #[cfg(windows)]
        {
            use std::path::{Component, Prefix};
            // No UNC, device paths or shell namespace lookups for network objects.
            if !matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            {
                return Self::by_type(path, folder);
            }
            // Most Windows types share a single association. Only containers,
            // programs and shortcuts need to be resolved by their actual path.
            if !folder
                && !path.extension().is_some_and(|ext| {
                    [
                        "exe",
                        "lnk",
                        "url",
                        "ico",
                        "cur",
                        "ani",
                        "scr",
                        "msc",
                        "appref-ms",
                    ]
                    .iter()
                    .any(|suffix| ext.eq_ignore_ascii_case(suffix))
                })
            {
                return Self::by_type(path, false);
            }
        }
        Self::Local(path.to_owned(), folder)
    }

    fn for_drive(
        path: &Path,
        folder: bool,
        drive: Option<DriveKind>,
        icons: IconOptions,
        link: bool,
    ) -> Self {
        if drive.is_none() || icons.mode != IconMode::System || !path.is_absolute() {
            return Self::by_type(path, folder);
        }
        let details = match drive {
            Some(DriveKind::Network) => icons.network,
            Some(DriveKind::Removable | DriveKind::Optical) => icons.removable,
            _ => icons.local,
        };
        let is_link = link || shortcut(path);
        let program = path.extension().is_some_and(|ext| {
            ["exe", "scr", "msc", "app", "appimage"]
                .iter()
                .any(|suffix| ext.eq_ignore_ascii_case(suffix))
        });
        if is_link || program {
            if !details.allows(is_link) {
                return Self::by_type(path, folder);
            }
            #[cfg(windows)]
            if drive == Some(DriveKind::Network)
                && !folder
                && (drives::is_share(path)
                    || matches!(Self::from_path(path, false, true), Self::Local(..)))
            {
                return Self::Network(path.to_owned());
            }
        } else if drive != Some(DriveKind::Local) {
            return Self::by_type(path, folder);
        }
        Self::from_path(path, folder, true)
    }

    fn fallback(&self) -> Option<Self> {
        match self {
            Self::Local(path, folder) => Some(Self::by_type(path, *folder)),
            #[cfg(windows)]
            Self::Network(path) => Some(Self::by_type(path, false)),
            Self::File(ext) if !ext.is_empty() => Some(Self::File(OsString::new())),
            _ => None,
        }
    }
}

/// A file-list image. Its appearance comes from the desktop, independent of
/// the pane's layout, selection color or light/dark theme.
#[derive(IntoElement)]
pub struct FileIcon {
    key: IconKey,
    size: f32,
}

impl FileIcon {
    /// Use a visible row's Windows image without starting a Shell lookup.
    #[cfg(windows)]
    pub fn cached_drag_image(
        paths: &gpui_kit::FileDragPaths,
        edge: u32,
        cx: &App,
    ) -> Option<Arc<RenderImage>> {
        let [(path, folder)] = paths.entries() else {
            return None;
        };
        let icons = cx.try_global::<Icons>()?.state.borrow();
        let key = IconKey::from_path(path, *folder, true);
        let (icon, size) = icons.drag_icon(key)?;
        drives::shell::resize_icon(icon, size, edge)
    }

    /// Windows provides stock images for uncached files, folders and stacks.
    #[cfg(windows)]
    pub fn stock_drag_image(
        paths: &gpui_kit::FileDragPaths,
        edge: u32,
    ) -> Option<Arc<RenderImage>> {
        drives::shell::stock_icon(paths, edge)
    }

    pub(crate) fn sized(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn local_folder(path: &Path) -> Self {
        Self {
            key: IconKey::from_path(path, true, true),
            size: 1.,
        }
    }

    /// Safe for settings samples and paths that are not on this computer.
    pub fn by_type(path: &Path, folder: bool) -> Self {
        Self {
            key: IconKey::by_type(path, folder),
            size: 1.,
        }
    }
}

impl FilePane {
    pub fn current_folder_icon(&self) -> FileIcon {
        self.path_icon(&self.folder.path, true, 1., false)
    }

    pub(crate) fn path_icon(&self, path: &Path, folder: bool, size: f32, link: bool) -> FileIcon {
        let local = self.folder.source.local_staging() && !self.folder.source.is_remote();
        let drive = local.then(|| {
            #[cfg(windows)]
            if drives::is_share(path) {
                return DriveKind::Network;
            }
            self.drives
                .current(path)
                .map_or(DriveKind::Local, |d| d.kind)
        });
        FileIcon {
            key: IconKey::for_drive(path, folder, drive, self.options.icons, link),
            size,
        }
    }
}

impl RenderOnce for FileIcon {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let owner = win.current_view();
        let pixels = f32::from(win.rem_size()) * self.size * win.scale_factor();
        let edge = match pixels.ceil() as u32 {
            0..=16 => 16,
            17..=32 => 32,
            33..=48 => 48,
            _ => 96,
        };
        let folder = matches!(self.key, IconKey::Folder | IconKey::Local(_, true));
        let neutral = cx.theme().muted_foreground;
        let cache = Icons::shared(cx);
        let mut state = cache.state.borrow_mut();
        let appearance = win.appearance();
        if state
            .appearance
            .replace(appearance)
            .is_some_and(|old| old != appearance)
        {
            state.invalidate(None);
        }
        let mut request = (self.key, edge);
        let content = loop {
            if let Some(image) = cache.lookup(&mut state, &request, owner) {
                let image = img(image).size_full();
                #[cfg(feature = "test-support")]
                let image = div()
                    .size_full()
                    .id(if folder {
                        "system-folder-icon"
                    } else {
                        "system-file-icon"
                    })
                    .test_support()
                    .child(image);
                break image.into_any_element();
            }
            if let Some(generic) = request.0.fallback() {
                request.0 = generic;
            } else {
                // A fixed-size placeholder keeps rows stable while loading and
                // provides a neutral last resort on desktops without a theme.
                let glyph = if folder {
                    IconName::Folder
                } else {
                    IconName::File
                };
                break Icon::new(glyph)
                    .size(rems(self.size))
                    .text_color(neutral)
                    .into_any_element();
            }
        };
        div().size(rems(self.size)).flex_none().child(content)
    }
}

type Request = (IconKey, u32);
type Loaded = Option<Arc<RenderImage>>;

struct Cached {
    icon: Loaded,
    seen: Instant,
    loaded: Instant,
    stale: bool,
}

impl Cached {
    fn new(icon: Loaded) -> Self {
        Self {
            icon,
            seen: Instant::now(),
            loaded: Instant::now(),
            stale: false,
        }
    }
}

#[derive(Default)]
struct State {
    ready: LinkedHashMap<Request, Cached>,
    appearance: Option<WindowAppearance>,
    pending: HashMap<Request, HashSet<EntityId>>,
    deferred: HashSet<EntityId>,
}

struct Icons {
    // Cancel the consumer before dropping the last sender at app shutdown.
    _receiver: Task<()>,
    state: RefCell<State>,
    jobs: async_channel::Sender<Request>,
}

impl Global for Icons {}

const MAX_PENDING: usize = 192;
const MAX_READY: usize = 768;

impl Icons {
    fn shared(cx: &mut App) -> &Self {
        if !cx.has_global::<Self>() {
            let (jobs, requests) = async_channel::bounded::<Request>(MAX_PENDING);
            let (results, done) = async_channel::bounded(MAX_PENDING);
            if cx.is_test() {
                // GPUI's deterministic scheduler cannot be woken by an external
                // thread. Run the same desktop lookup on its simulated executor.
                cx.background_spawn(async move {
                    while let Ok((key, edge)) = requests.recv().await {
                        let icon = {
                            #[cfg(windows)]
                            let _shell = drives::shell::Apartment::new();
                            load(&key, edge)
                        };
                        if results.send(((key, edge), icon)).await.is_err() {
                            break;
                        }
                    }
                })
                .detach();
            } else {
                let _ = std::thread::Builder::new()
                    .name("system-icons".into())
                    .spawn(move || {
                        #[cfg(windows)]
                        let _shell = drives::shell::Apartment::new();
                        while let Ok((key, edge)) = requests.recv_blocking() {
                            let icon = load(&key, edge);
                            if results.send_blocking(((key, edge), icon)).is_err() {
                                break;
                            }
                        }
                    });
            }
            let receiver = cx.spawn(async move |cx| {
                while let Ok(first) = done.recv().await {
                    // Coalesce bursts into at most one invalidation per view per frame.
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    cx.update(|cx| {
                        let mut redraw = HashSet::new();
                        let mut release = Vec::new();
                        {
                            let mut state = cx.global::<Self>().state.borrow_mut();
                            for (request, icon) in std::iter::once(first)
                                .chain(std::iter::from_fn(|| done.try_recv().ok()))
                            {
                                if let Some(owners) = state.pending.remove(&request) {
                                    redraw.extend(owners);
                                }
                                if let Some(old) = state.ready.insert(request, Cached::new(icon))
                                    && let Some(image) = old.icon
                                {
                                    release.push(image);
                                }
                                if state.ready.len() > MAX_READY
                                    && let Some((_, old)) = state.ready.pop_front()
                                    && let Some(image) = old.icon
                                {
                                    release.push(image);
                                }
                            }
                            redraw.extend(state.deferred.drain());
                        }
                        for image in release {
                            cx.drop_image(image, None);
                        }
                        for view in redraw {
                            cx.notify(view);
                        }
                    });
                }
            });
            cx.set_global(Self {
                _receiver: receiver,
                jobs,
                state: RefCell::default(),
            });
        }
        cx.global::<Self>()
    }

    fn lookup(&self, state: &mut State, request: &Request, view: EntityId) -> Loaded {
        let current = if let Some(cached) = state.ready.to_back(request) {
            cached.seen = Instant::now();
            if !cached.stale && cached.loaded.elapsed() < REFRESH_INTERVAL {
                return cached.icon.clone();
            }
            cached.icon.clone()
        } else {
            // If all slots are visible, fall back to the shared type instead of
            // causing a redraw/eviction loop in very dense multi-pane windows.
            if state.ready.len() >= MAX_READY
                && state
                    .ready
                    .front()
                    .is_some_and(|(_, oldest)| oldest.seen.elapsed() < Duration::from_millis(150))
                && request.0.fallback().is_some()
            {
                return None;
            }
            None
        };
        if let Some(views) = state.pending.get_mut(request) {
            views.insert(view);
        } else if state.pending.len() >= MAX_PENDING {
            state.deferred.insert(view);
        } else if self.jobs.try_send(request.clone()).is_ok() {
            state.pending.insert(request.clone(), HashSet::from([view]));
        }
        current
    }
}

// Revalidate associations on the next render without blanking visible rows.
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);

impl State {
    #[cfg(windows)]
    fn drag_icon(&self, mut key: IconKey) -> Option<(&Arc<RenderImage>, u32)> {
        loop {
            for size in [96, 48, 32, 16] {
                if let Some(entry) = self.ready.get(&(key.clone(), size))
                    && !entry.stale
                    && let Some(icon) = &entry.icon
                {
                    return Some((icon, size));
                }
            }
            key = key.fallback()?;
        }
    }

    fn invalidate(&mut self, folder: Option<&Path>) {
        #[cfg(target_os = "linux")]
        linux::invalidate();
        for ((key, _), cached) in &mut self.ready {
            let item = match key {
                IconKey::Local(path, _) => Some(path),
                #[cfg(windows)]
                IconKey::Network(path) => Some(path),
                _ => None,
            };
            cached.stale |= match (folder, item) {
                (Some(path), Some(item)) => item == path || item.parent() == Some(path),
                _ => true,
            };
        }
    }
}

pub(super) fn refresh_folder(path: &Path, cx: &App) {
    if let Some(icons) = cx.try_global::<Icons>() {
        icons.state.borrow_mut().invalidate(Some(path));
    }
}

#[cfg(windows)]
use drives::shell::load;

#[cfg(not(windows))]
fn load(key: &IconKey, edge: u32) -> Loaded {
    #[cfg(target_os = "macos")]
    let mut image = macos::load(key, edge)?;
    #[cfg(target_os = "linux")]
    let mut image = linux::load(key, edge)?;
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let mut image = {
        let _ = (key, edge);
        None::<image::RgbaImage>?
    };
    // GPUI's RenderImage stores BGRA on every supported desktop.
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}
