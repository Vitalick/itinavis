use super::*;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use itinavis_terminal::{Emulation, Palette, PaletteOverrides, Scheme, Selection, Session};
use percent_encoding::percent_decode_str;
use std::{path::Path, sync::LazyLock};

mod alerts;
pub(crate) use alerts::Bell;
mod clipboard;
mod colors;
pub(crate) mod design;
mod dispatch;
pub(crate) mod encoding;
pub(crate) use dispatch::{Dispatch, Library};
mod font_size;
mod frame;
mod thumbnail;
pub(crate) use font_size::FontSize;
use font_size::{FONT, Zoom};
pub(crate) use thumbnail::TerminalThumbnail;
mod output;
mod paste;
pub(super) use colors::scheme_label;
mod hex;
mod history;
#[cfg(test)]
#[path = "terminal/tests.rs"]
mod interaction_tests;
mod journal;
mod local;
mod location;
#[cfg(test)]
pub(crate) use location::assert_posix_directories;
mod lock;
mod pointer;
pub(crate) use pointer::ScrollSpeed;
mod profile;
pub(crate) use profile::{Face, Keymap, Logging};
mod session_end;
pub(crate) mod ssh_log;
mod stream;
use local::Launch;
pub(crate) use local::network_path;
pub(crate) use stream::{StreamFields, StreamKind, StreamTarget};

pub(super) const INPUT_CONTEXT: &str = "TerminalInput";
const DISPATCH_CONTEXT: &str = "TerminalDispatchInput";

fn shortcut_item(name: &str, key: &str) -> PopupMenuItem {
    crate::menus::action_icon(name, itinavis_files_ui::menu_item(label(name), key, None))
}

pub(super) fn bind_input_keys(cx: &mut App) {
    // Keep tree shortcuts local to the list. The filter and inline editor
    // retain normal text editing bindings.
    cx.bind_keys(
        [
            "ctrl-c",
            "cmd-c",
            "ctrl-v",
            "cmd-v",
            "ctrl-x",
            "cmd-x",
            "enter",
            "shift-enter",
            "alt-enter",
            "f2",
            "delete",
            "up",
            "down",
        ]
        .map(|key| KeyBinding::new(key, NoAction, Some("CommandTree"))),
    );
    // GPUI resolves the window root's traversal and clipboard actions before raw
    // key events. Suppress those actions only while a PTY owns keyboard input.
    for context in [INPUT_CONTEXT, DISPATCH_CONTEXT] {
        cx.bind_keys(
            [
                "tab",
                "shift-tab",
                "ctrl-c",
                "cmd-c",
                "ctrl-v",
                "cmd-v",
                "ctrl-shift-v",
                "shift-insert",
            ]
            .map(|key| KeyBinding::new(key, NoAction, Some(context))),
        );
    }
}

pub(crate) const FONT_SAMPLE: &str = "0O 1Il Aa {} ->";

#[derive(Clone, Default)]
pub(crate) struct Appearance {
    family: Option<SharedString>,
    profile_font: bool,
    profile_face: bool,
    profile_options: bool,
    options: design::Options,
    face: Face,
    size: FontSize,
    colors: PaletteOverrides,
}

impl Appearance {
    fn styled_font(family: SharedString, face: Face) -> Font {
        let mut f = font(family);
        f.weight = FontWeight(f32::from(face.weight));
        if face.italic {
            f.style = FontStyle::Italic;
        }
        f
    }

    pub(crate) fn new(
        family: Option<&str>,
        size: FontSize,
        face: Option<Face>,
        colors: PaletteOverrides,
        cx: &App,
    ) -> Self {
        // A missing font can resolve to the platform's proportional UI face.
        // Keep the requested name in the profile and use a fixed grid locally.
        let profile_face = face.is_some();
        let face = face.unwrap_or_default();
        Self {
            profile_font: family.is_some(),
            profile_face,
            profile_options: false,
            options: Default::default(),
            family: Self::resolve(family, face, cx),
            size,
            face,
            colors,
        }
    }

    pub(crate) fn with_options(mut self, options: Option<&design::Options>) -> Self {
        self.profile_options = options.is_some();
        self.options = options.cloned().unwrap_or_default();
        self
    }

    pub(crate) fn inherit(&mut self, settings: &Settings, cx: &App) {
        self.inherit_font(settings, cx);
        if !self.profile_options {
            self.options.clone_from(&settings.terminal_style.options);
        }
    }

    fn inherit_font(&mut self, settings: &Settings, cx: &App) {
        self.size = self.size.with_application(settings.terminal_font_size);
        if !self.profile_face {
            self.face = settings.terminal_style.face;
        }
        if !self.profile_font {
            self.family = Self::resolve(settings.terminal_font.as_deref(), self.face, cx);
        }
    }

    pub(crate) fn inherit_colors(&mut self, settings: &Settings) {
        let base = settings.terminal_style.colors;
        self.colors.foreground = self.colors.foreground.or(base.foreground);
        self.colors.background = self.colors.background.or(base.background);
        self.colors.ansi = self.colors.ansi.or(base.ansi);
    }

    fn monospaced(name: &str, face: Face, cx: &App) -> bool {
        if name.is_empty()
            || name.starts_with('@')
            || name.chars().count() > 128
            || name.contains(char::is_control)
        {
            return false;
        }
        let fonts = cx.text_system();
        let id = fonts.resolve_font(&Self::styled_font(name.to_owned().into(), face));
        let width = |ch| fonts.advance(id, px(32.), ch).map(|size| size.width);
        matches!((width('i'), width('W'), width('0')), (Ok(a), Ok(b), Ok(c)) if a == b && b == c && a > px(0.))
    }

    fn resolve(family: Option<&str>, face: Face, cx: &App) -> Option<SharedString> {
        let name = family?;
        let actual = cx
            .text_system()
            .all_font_names()
            .into_iter()
            .find(|f| f.eq_ignore_ascii_case(name))?;
        Self::monospaced(&actual, face, cx).then(|| actual.into())
    }

    pub(crate) fn installed(win: &Window, cx: &App) -> Vec<String> {
        let mut names = cx.text_system().all_font_names();
        names.retain(|name| {
            if !Self::monospaced(name, Face::default(), cx) {
                return false;
            }
            // A symbol font can pass the width test if the platform returns
            // the same missing glyph for each letter. Require the sample to
            // be drawable by the listed family without a fallback.
            let system = win.text_system();
            let run = TextRun {
                font: font(name.clone()),
                len: FONT_SAMPLE.len(),
                ..Default::default()
            };
            let id = system.resolve_font(&run.font);
            let sample = system.shape_line(FONT_SAMPLE.into(), win.rem_size(), &[run], None);
            !sample.runs.is_empty()
                && sample.runs.iter().all(|r| {
                    r.font_id == id
                        && !r.glyphs.is_empty()
                        && r.glyphs.iter().all(|g| g.id != GlyphId(0))
                })
        });
        names.sort_by_cached_key(|s| s.to_lowercase());
        names.dedup();
        names
    }

    pub(crate) fn preferred(settings: &Settings, cx: &App) -> Self {
        Self::new(
            settings.terminal_font.as_deref(),
            FontSize::default().with_application(settings.terminal_font_size),
            Some(settings.terminal_style.face),
            settings.terminal_style.colors,
            cx,
        )
        .with_options(Some(&settings.terminal_style.options))
    }

    pub(crate) fn uses_custom_font(&self) -> bool {
        self.family.is_some()
    }

    fn font(&self) -> Font {
        let mut font = Self::styled_font(
            self.family.clone().unwrap_or_else(|| FONT.into()),
            self.face,
        );
        font.features = itinavis_ui_components::ligature_features(self.options.ligatures);
        font
    }

    // Both text drawing and pointer/PTY geometry must use the same cell size.
    fn metrics(&self) -> (AbsoluteLength, AbsoluteLength) {
        let size = f32::from(self.size.pixels());
        (
            px(size).into(),
            px((size * 1.4 * f32::from(self.options.line_spacing) / 100.).ceil()).into(),
        )
    }

    pub(crate) fn palette(&self, scheme: Scheme, cx: &App) -> Palette {
        let theme = cx.theme();
        scheme.styled_palette(
            packed(theme.foreground),
            packed(theme.background),
            theme.is_dark(),
            self.options.surface(self.colors),
            self.options.text,
        )
    }
}

/// The first PTY request and the VT parser must agree before the first frame.
/// The measured viewport replaces only the grid, never the history limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Dimensions {
    pub cols: u16,
    pub rows: u16,
    pub scrollback: usize,
}

impl Dimensions {
    pub const COLS: std::ops::RangeInclusive<u32> = 10..=600;
    pub const ROWS: std::ops::RangeInclusive<u32> = 2..=300;
    pub const MAX_SCROLLBACK: u32 = 10_000;

    pub fn new(cols: u32, rows: u32, scrollback: u32) -> Self {
        Self {
            cols: cols.clamp(*Self::COLS.start(), *Self::COLS.end()) as u16,
            rows: rows.clamp(*Self::ROWS.start(), *Self::ROWS.end()) as u16,
            scrollback: scrollback.min(Self::MAX_SCROLLBACK) as usize,
        }
    }
}

impl Default for Dimensions {
    fn default() -> Self {
        Self::new(80, 24, 4000)
    }
}

#[derive(Default)]
struct Directory {
    path: Option<PathBuf>,
    local: bool,
    host: Option<String>,
    powershell: Option<String>,
    query: Option<location::Query>,
    wsl: bool,
    changed: bool,
    stale: bool,
    replies: Vec<u8>,
    emulation: Emulation,
    focus_events: bool,
    cursor_sequence: output::CursorSequence,
    bell_bytes: usize,
}

fn absolute(path: &str) -> Option<PathBuf> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|p| matches!(p, "." | ".."))
    {
        return None;
    }
    Some(path.into())
}

impl vt100::Callbacks for Directory {
    fn audible_bell(&mut self, _: &mut vt100::Screen) {
        self.bell_bytes += 1; // BEL
    }

    fn visual_bell(&mut self, _: &mut vt100::Screen) {
        self.bell_bytes += 2; // ESC g
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        i1: Option<u8>,
        i2: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        if i2.is_some() || self.replies.len() >= 4096 {
            return;
        }
        let param = params
            .first()
            .and_then(|p| p.first())
            .copied()
            .unwrap_or_default();
        match (i1, command, param) {
            (None, 'n', 5) => self.replies.extend_from_slice(b"\x1b[0n"),
            (None | Some(b'?'), 'n', 6) => {
                let (r, c) = screen.cursor_position();
                let prefix = if i1.is_some() { "?" } else { "" };
                self.replies
                    .extend_from_slice(format!("\x1b[{prefix}{};{}R", r + 1, c + 1).as_bytes());
            }
            (None, 'c', 0) => self
                .replies
                .extend_from_slice(self.emulation.primary_device_attributes()),
            (Some(b'?'), 'h' | 'l', _) if params.contains(&&[1004][..]) => {
                self.focus_events = command == 'h'
            }
            _ => {}
        }
    }

    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        let Some((code, rest)) = params.split_first() else {
            return;
        };
        let joined = rest.join(&b';');
        let Ok(value) = str::from_utf8(&joined) else {
            return;
        };
        let path = match *code {
            b"777"
                if self
                    .query
                    .as_ref()
                    .is_some_and(|q| value.starts_with(&q.token)) =>
            {
                let query = self.query.take().unwrap();
                let path = query.parse(value, self);
                let _ = query.reply.try_send(path.is_some());
                path
            }
            b"777" if self.powershell.is_some() => {
                let Some(encoded) = self
                    .powershell
                    .as_deref()
                    .and_then(|token| value.strip_prefix(token))
                else {
                    return;
                };
                percent_decode_str(encoded)
                    .decode_utf8()
                    .ok()
                    .and_then(|path| local::powershell_path(&path))
            }
            // In an integrated shell only the prompt can report a path. A
            // nested remote program's OSC 7 must not redirect local files.
            _ if self.powershell.is_some() => return,
            b"7" => value.strip_prefix("file://").and_then(|v| {
                let (host, path) = v.split_at(v.find('/')?);
                if !host.is_empty()
                    && !(self.local && host.eq_ignore_ascii_case("localhost"))
                    && self
                        .host
                        .as_ref()
                        .is_some_and(|expected| !host.eq_ignore_ascii_case(expected))
                {
                    return None;
                }
                let path = percent_decode_str(path).decode_utf8().ok()?;
                if self.wsl {
                    local::wsl_path(&path)
                } else if self.local {
                    local::reported_path(&path)
                } else {
                    absolute(&path)
                }
            }),
            b"9" if self.local && !self.wsl && value.starts_with("9;") => {
                let path = &value[2..];
                local::reported_path(
                    path.strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(path),
                )
            }
            b"777" if !self.local && value.starts_with("itinavis;") => {
                value.strip_prefix("itinavis;").and_then(absolute)
            }
            _ => return,
        };
        self.changed |= self.path != path;
        self.stale = path.is_none();
        self.path = path;
    }
}

fn change_dir(path: &Path) -> Option<Vec<u8>> {
    let raw = path.to_str()?.replace('\\', "/");
    absolute(&raw)?;
    Some(format!("cd '{}'\r", raw.replace('\'', "'\\''")).into_bytes())
}

// Readline-style word and line movement when typing directly into a Mac terminal.
fn mac_cursor_key(key: &Keystroke) -> Option<&'static [u8]> {
    match key.key.as_str() {
        "left" if key.modifiers == Modifiers::alt() => Some(b"\x1bb"),
        "right" if key.modifiers == Modifiers::alt() => Some(b"\x1bf"),
        "left" if key.modifiers == Modifiers::command() => Some(b"\x01"),
        "right" if key.modifiers == Modifiers::command() => Some(b"\x05"),
        _ => None,
    }
}

fn cursor_key(application: bool, last: u8) -> [u8; 3] {
    [27, if application { b'O' } else { b'[' }, last]
}

fn key_bytes(key: &Keystroke, application: bool, emulation: Emulation) -> Option<Vec<u8>> {
    // Platform shortcuts belong to the desktop, even when GPUI also reports a
    // printable key_char. This encoder is shared with multi-session input.
    if key.modifiers.platform {
        return None;
    }
    let name = key.key.as_str();
    if key.modifiers.control
        && key.modifiers.alt
        && let Some(s) = &key.key_char
    {
        return Some(s.as_bytes().to_vec());
    }
    if key.modifiers.control && name == "space" {
        return Some(vec![0]);
    }
    if key.modifiers.control && name.len() == 1 {
        let c = name.as_bytes()[0].to_ascii_uppercase();
        return (b'@'..=b'_').contains(&c).then(|| vec![c & 31]);
    }
    // macOS may also supply a composed character for Option+letter (e.g.
    // Option+F produces ƒ). A Meta shortcut needs the letter after ESC.
    if key.modifiers.alt
        && let [letter] = name.as_bytes()
        && letter.is_ascii_alphabetic()
    {
        return Some(vec![
            27,
            if key.modifiers.shift {
                letter.to_ascii_uppercase()
            } else {
                *letter
            },
        ]);
    }
    let bytes = match name {
        "enter" => "\r",
        "backspace" if key.modifiers.control => "\x17",
        "backspace" if matches!(emulation, Emulation::Ansi | Emulation::Vt100) => "\x08",
        "backspace" => "\x7f",
        "tab" if key.modifiers.shift => "\x1b[Z",
        "tab" => "\t",
        "escape" => "\x1b",
        "space" => " ",
        "up" | "down" | "left" | "right" | "home" | "end" => {
            let last = match name {
                "up" => b'A',
                "down" => b'B',
                "right" => b'C',
                "left" => b'D',
                "home" => b'H',
                _ => b'F',
            };
            let modifier = 1
                + u8::from(key.modifiers.shift)
                + 2 * u8::from(key.modifiers.alt)
                + 4 * u8::from(key.modifiers.control);
            if modifier > 1 && matches!(emulation, Emulation::Xterm | Emulation::Xterm256) {
                return Some(vec![27, b'[', b'1', b';', b'0' + modifier, last]);
            }
            return Some(cursor_key(application, last).to_vec());
        }
        "delete" => "\x1b[3~",
        "insert" => "\x1b[2~",
        "pageup" => "\x1b[5~",
        "pagedown" => "\x1b[6~",
        "f1" | "f2" | "f3" | "f4" | "f5" if emulation == Emulation::Linux => {
            return Some(vec![27, b'[', b'[', b'A' + (name.as_bytes()[1] - b'1')]);
        }
        "f1" => "\x1bOP",
        "f2" => "\x1bOQ",
        "f3" => "\x1bOR",
        "f4" => "\x1bOS",
        "f5" => "\x1b[15~",
        "f6" => "\x1b[17~",
        "f7" => "\x1b[18~",
        "f8" => "\x1b[19~",
        "f9" => "\x1b[20~",
        "f10" => "\x1b[21~",
        "f11" => "\x1b[23~",
        "f12" => "\x1b[24~",
        _ => key
            .key_char
            .as_deref()
            .or_else(|| (name.chars().count() == 1).then_some(name))?,
    };
    let mut result = bytes.as_bytes().to_vec();
    if key.modifiers.alt {
        result.insert(0, 27);
    }
    Some(result)
}

#[derive(Clone, Copy)]
enum CopyMode {
    Normal,
    Block,
    ScreenRows,
}

pub(super) struct Shell {
    owner: WeakEntity<Workspace>,
    bound_window: Option<AnyWindowHandle>,
    guard: Option<Arc<lock::Guard>>,
    epoch: u64,
    pub title: String,
    pub focus: FocusHandle,
    terminal: Box<dyn Session>,
    local: Option<Launch>,
    stream: Option<itinavis_local::transport::Profile>,
    parser: vt100::Parser<Directory>,
    display: frame::Display,
    decoder: encoding::Stream,
    tab_encoding: Option<encoding::Encoding>,
    scrollback: usize,
    scheme: Scheme,
    appearance: Appearance,
    pub(crate) linked_files: Option<EntityId>,
    pub(crate) loading_files: bool,
    pub(crate) file_axis: SplitAxis,
    auto_files: bool,
    error: Option<String>,
    closed: bool,
    final_scroll: ScrollHandle,
    ssh_log: ssh_log::LogView,
    pub(crate) unread: bool,
    alerts: alerts::Alerts,
    pointer: pointer::Pointer,
    search: history::Search,
    recording: Option<async_channel::Sender<Vec<u8>>>,
    keymap: Keymap,
    log_offer: Option<Logging>,
    hex: Option<Entity<hex::Inspector>>,
    log_id: u64,
    draft: Option<Entity<gpui_kit::component::input::TextareaState>>,
    focus_events: Option<[Subscription; 3]>,
    _read: Task<()>,
}

impl Shell {
    pub fn new(
        terminal: impl Session,
        title: String,
        owner: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_dimensions(terminal, title, owner, Dimensions::default(), cx)
    }

    pub(crate) fn with_dimensions(
        terminal: impl Session,
        title: String,
        owner: WeakEntity<Workspace>,
        dimensions: Dimensions,
        cx: &mut Context<Self>,
    ) -> Self {
        let reader = terminal.output();
        let emulation = terminal.emulation();
        let task = cx.spawn(async move |shell, cx| {
            let mut consecutive = 0;
            while let Ok(first) = reader.recv().await {
                let Ok(request) = shell.update(cx, |s, cx| s.consume(first, &reader, cx)) else {
                    return;
                };
                if let Some((owner, follow)) = request {
                    let _ = owner.update(cx, |w, cx| {
                        if follow && let Some(view) = shell.upgrade() {
                            w.follow_terminal_directory(&view, cx);
                        }
                        cx.notify();
                    });
                }
                if reader.is_empty() {
                    consecutive = 0;
                } else {
                    output::yield_to_input(&mut consecutive, cx).await;
                }
            }
            let _ = shell.update(cx, |s, cx| {
                s.closed = true;
                s.finish_ssh_log();
                if s.parser.screen().scrollback() == 0 {
                    s.final_scroll.scroll_to_bottom();
                }
                s.recording = None;
                if let Some(hex) = &s.hex {
                    hex.update(cx, |view, cx| view.disconnect(cx));
                }
                let _ = s.owner.update(cx, |w, cx| {
                    // SSH disconnects are handled once per transport. A raw
                    // stream owns its transport and reports its own failure.
                    if s.stream.is_some() && s.terminal.end_reason().is_some() {
                        transfer::signal(w.settings.transfer.sound_disconnect);
                    }
                    cx.notify();
                });
                cx.notify();
            });
        });
        let host = title
            .rsplit_once('@')
            .and_then(|(_, host)| host.rsplit_once(':'))
            .map(|(host, _)| host.to_owned());
        Self {
            ssh_log: Self::monitor_ssh(&terminal, cx),
            terminal: Box::new(terminal),
            bound_window: None,
            guard: None,
            epoch: 0,
            owner,
            local: None,
            stream: None,
            title,
            focus: cx.focus_handle(),
            scrollback: dimensions.scrollback,
            display: frame::Display::default(),
            decoder: Default::default(),
            tab_encoding: None,
            parser: vt100::Parser::new_with_callbacks(
                dimensions.rows,
                dimensions.cols,
                dimensions.scrollback,
                Directory {
                    emulation,
                    host,
                    ..Directory::default()
                },
            ),
            scheme: Scheme::default(),
            appearance: Appearance::default(),
            linked_files: None,
            loading_files: false,
            file_axis: SplitAxis::Rows,
            auto_files: false,
            error: None,
            closed: false,
            final_scroll: ScrollHandle::new(),
            unread: false,
            alerts: Default::default(),
            pointer: pointer::Pointer::default(),
            search: history::Search::default(),
            recording: None,
            keymap: Keymap::default(),
            log_offer: None,
            hex: None,
            log_id: 0,
            draft: None,
            focus_events: None,
            _read: task,
        }
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(crate) fn guide_output(&self) -> String {
        self.parser.screen().contents()
    }

    pub(crate) fn exited_normally(&self) -> bool {
        self.closed && self.terminal.exit_code().is_some()
    }

    pub(crate) fn rebind(
        &mut self,
        owner: WeakEntity<Workspace>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.owner = owner;
        self.bound_window = Some(win.window_handle());
        self.end_inspection(cx);
        self.epoch += 1;
        self.display = frame::Display::default();
        self.pointer.grid = Default::default();
        self.linked_files = None;
        self.auto_files = false;
        self.loading_files = false;
        self.parser.callbacks_mut().query = None;
        self.focus_events = None;
        if let Some(draft) = self.draft.take() {
            let text = draft.read(cx).value();
            self.draft = Some(cx.new(|cx| {
                gpui_kit::component::input::TextareaState::new(win, cx)
                    .auto_grow(1, 4)
                    .default_value(text)
            }));
        }
        cx.notify();
    }

    pub(crate) fn has_files(&self) -> bool {
        self.stream.is_none()
    }

    pub(crate) fn set_appearance(
        &mut self,
        scheme: Scheme,
        mut appearance: Appearance,
        cx: &mut Context<Self>,
    ) {
        self.scheme = scheme;
        appearance.size = appearance.size.preserve_zoom(self.appearance.size);
        self.appearance = appearance;
        cx.notify();
    }

    pub(crate) fn set_terminal_options(&mut self, keys: Option<Keymap>, logging: Option<Logging>) {
        self.keymap = keys.unwrap_or_default();
        self.log_offer = logging.filter(|mode| *mode != Logging::Off);
    }

    fn encoding(&self) -> encoding::Encoding {
        self.tab_encoding
            .unwrap_or(self.appearance.options.encoding)
    }

    fn send(&mut self, data: Vec<u8>, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.pointer.selected = None;
        self.parser.screen_mut().set_scrollback(0);
        let submitted = data.iter().any(|b| matches!(b, b'\r' | b'\n'));
        let Some(data) = self.encoding().encode(data) else {
            self.error = Some(format!(
                "{} · {}",
                self.encoding().name(),
                label("terminal.encoding.invalid")
            ));
            cx.notify();
            return;
        };
        self.error = self.terminal.send(data).err().map(|e| e.to_string());
        if self.error.is_none() && submitted {
            self.parser.callbacks_mut().stale = true;
        }
        cx.notify();
    }

    pub(crate) fn reported_folder(&self) -> Result<Option<PathBuf>, &'static str> {
        if self.locked() {
            return Err("terminal.lock.locked");
        }
        let dir = self.parser.callbacks();
        if dir.stale || self.stream.is_some() {
            return Err("terminal.directory.unknown_dir");
        }
        Ok(dir.path.clone())
    }

    fn copy(&self, mode: CopyMode, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let screen = self.parser.screen();
        let text = match (mode, self.pointer.selected) {
            (CopyMode::Block, None) => return,
            (CopyMode::Block, Some(s)) => s.as_block().text(screen),
            (CopyMode::ScreenRows, Some(s)) => s.text_with_wraps(screen),
            (CopyMode::ScreenRows, None) => screen
                .rows(0, screen.size().1)
                .collect::<Vec<_>>()
                .join("\n")
                .trim_end_matches('\n')
                .to_owned(),
            (CopyMode::Normal, Some(s)) => s.text(screen),
            (CopyMode::Normal, None) => screen.contents(),
        };
        if !text.is_empty() {
            if self.appearance.options.copy_style && clipboard::supported() {
                let selected = match mode {
                    CopyMode::Block => self.pointer.selected.map(Selection::as_block),
                    _ => self.pointer.selected,
                };
                let html = clipboard::html(
                    &text,
                    screen,
                    selected,
                    &self.appearance.palette(self.scheme, cx),
                    &self.appearance,
                );
                if clipboard::copy(&text, &html) {
                    return;
                }
            }
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let mods = key.modifiers;
        let command = mods.platform && cx.platform_info().is_mac() && !mods.control && !mods.alt;
        let control = mods.control && !mods.platform && !mods.alt;
        let shortcut = command || control;
        let clipboard = command || (control && mods.shift);
        if self.closed && key.key == "enter" && mods == Modifiers::default() && !event.is_held {
            self.reconnect_ssh(win, cx);
        } else if let Some(zoom) = Zoom::key(key, cx.platform_info().is_mac()) {
            self.zoom(zoom, cx);
        } else if key.key == "f"
            && if cx.platform_info().is_mac() {
                command && !mods.shift
            } else {
                control && mods.shift
            }
        {
            self.open_search(win, cx);
        } else if key.key == "f3"
            && (shortcut || (self.search.visible && !mods.alt && !mods.platform && !mods.control))
        {
            self.find_again(mods.shift, win, cx);
        } else if shortcut && mods.shift && key.key == "b" && self.pointer.selected.is_some() {
            self.copy(CopyMode::Block, cx);
        } else if (clipboard && key.key == "c") || (control && key.key == "insert") {
            self.copy(CopyMode::Normal, cx);
        } else if (clipboard && key.key.eq_ignore_ascii_case("v"))
            || (mods.shift && !mods.platform && !mods.alt && !mods.control && key.key == "insert")
        {
            self.paste(win, cx);
        } else if !self.closed
            && cx.platform_info().is_mac()
            && let Some(bytes) = mac_cursor_key(key)
        {
            self.send(bytes.to_vec(), cx);
        } else if mods.platform {
            return;
        } else if mods.shift && matches!(key.key.as_str(), "pageup" | "pagedown") {
            let screen = self.parser.screen_mut();
            let offset = screen.scrollback();
            let rows = usize::from(screen.size().0).saturating_sub(1);
            screen.set_scrollback(if key.key == "pageup" {
                offset + rows
            } else {
                offset.saturating_sub(rows)
            });
            self.pointer.selected = None;
            cx.notify();
        } else if !self.closed
            && let Some(bytes) = self.keymap.encode(
                key,
                self.parser.screen().application_cursor(),
                self.terminal.emulation(),
            )
        {
            self.send(bytes, cx);
        }
        win.prevent_default();
        cx.stop_propagation();
    }
}

fn clipboard_text(text: &str) -> String {
    let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.retain(|c| matches!(c, '\n' | '\t') || !c.is_control());
    text
}

pub(crate) fn packed(color: Hsla) -> u32 {
    let c = color.to_rgb();
    let [r, g, b] = [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8);
    u32::from_be_bytes([0, r, g, b])
}

#[cfg(test)]
fn palette(scheme: Scheme, cx: &App) -> Palette {
    Appearance::default().palette(scheme, cx)
}

#[cfg(test)]
fn screen_text(
    screen: &vt100::Screen,
    connected: bool,
    palette: &Palette,
    selected: Option<Selection>,
    appearance: &Appearance,
) -> Div {
    let (text, runs) = palette.render_selected(screen, connected, selected);
    styled_text(text.into(), &runs, palette, appearance)
}

#[cfg(test)]
fn styled_text(
    text: SharedString,
    runs: &[(std::ops::Range<usize>, itinavis_terminal::Style)],
    palette: &Palette,
    appearance: &Appearance,
) -> Div {
    let plain = palette.plain();
    let highlights = runs.iter().map(|(range, style)| {
        let highlight = HighlightStyle {
            color: Some(rgb(style.foreground()).into()),
            background_color: (style.background() != plain.background())
                .then(|| rgb(style.background()).into()),
            font_weight: style.is_bold().then_some(FontWeight::BOLD),
            font_style: style.is_italic().then_some(FontStyle::Italic),
            underline: style.is_underlined().then_some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        (range.clone(), highlight)
    });
    let (size, height) = appearance.metrics();
    div()
        .overflow_hidden()
        .font(appearance.font())
        .when(appearance.face.underline, |d| d.underline())
        .when(appearance.face.strike, |d| d.line_through())
        .text_size(size)
        .line_height(height)
        .whitespace_nowrap()
        .child(StyledText::new(text).with_highlights(highlights))
}

#[derive(IntoElement)]
struct Sample(Appearance, Palette);

impl RenderOnce for Sample {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        static SAMPLE: LazyLock<vt100::Parser> = LazyLock::new(|| {
            let mut parser = vt100::Parser::new(3, 32, 0);
            parser.process(
                b"\x1b[32mPS\x1b[0m ~/src> \x1b[93mGet-Item \x1b[37m'file.txt'\x1b[0m\r\n\
            \x1b[34massets/\x1b[0m  \x1b[97mfile.txt  \x1b[31mlog.tar\x1b[0m\r\nPS ~/src> ",
            );
            parser
        });
        let (_, line) = self.0.metrics();
        frame::Display::default()
            .view(
                SAMPLE.screen(),
                frame::CursorState::Active,
                &self.1,
                None,
                &self.0,
                win,
            )
            .relative()
            .w_full()
            .h(line.to_pixels(win.rem_size()) * 3.)
    }
}

pub(crate) fn preview_with(appearance: &Appearance, palette: &Palette, cx: &App) -> Div {
    div()
        .overflow_hidden()
        .child(Sample(appearance.clone(), palette.clone()))
        .px_3()
        .py_2()
        .rounded(cx.theme().radius)
        .bg(rgb(palette.plain().background()))
        .text_color(rgb(palette.plain().foreground()))
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A detached tab can be drawn once more by the previous window.
        // Its layout and focus listeners must not overwrite the new ones.
        if self
            .bound_window
            .is_some_and(|handle| handle != window.window_handle())
        {
            return div().into_any_element();
        }
        if !self.locked()
            && std::mem::take(&mut self.unread)
            && let Some(owner) = self.owner.upgrade()
        {
            gpui_kit::App::notify(cx, owner.entity_id());
        }
        if self.locked() {
            let owner = self.owner.clone();
            let id = cx.entity_id();
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .track_focus(&self.focus)
                .child(label("terminal.lock.locked"))
                .child(
                    Button::new("unlock-terminal")
                        .label(label("terminal.lock.unlock"))
                        .on_click(move |_, win, cx| {
                            let _ = owner.update(cx, |w, cx| {
                                if let Some((&tab, _)) = w.files.iter().find(|(_, s)| {
                                    s.shell.as_ref().is_some_and(|s| s.entity_id() == id)
                                }) {
                                    w.lock_dialog(tab, false, win, cx);
                                }
                            });
                        }),
                )
                .into_any_element();
        }
        if self.focus_events.is_none() {
            self.focus_events = Some([
                cx.observe_window_activation(window, |_, _, cx| cx.notify()),
                cx.on_focus(&self.focus, window, |s, _, cx| {
                    cx.notify();
                    if s.parser.callbacks().focus_events {
                        s.report(b"\x1b[I".to_vec(), cx);
                    }
                }),
                cx.on_blur(&self.focus, window, |s, _, cx| {
                    cx.notify();
                    if s.parser.callbacks().focus_events {
                        s.report(b"\x1b[O".to_vec(), cx);
                    }
                }),
            ]);
        }
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let epoch = self.epoch;
        let focused = self.focus.is_focused(window);
        let palette = self.appearance.palette(self.scheme, cx);
        let view = cx.weak_entity();
        let menu_owner = view.clone();
        let encoding = self.encoding();
        let workspace = self.owner.clone();
        let menu_size = self.appearance.size;
        let mac = cx.platform_info().is_mac();
        let muted = self.alerts.muted;
        if screen.scrollback() == 0 {
            self.alerts.new_output = false;
        }
        let selected = self.pointer.selected.is_some();
        let recording = self.recording.is_some();
        let closed = self.closed;
        let alternate = screen.alternate_screen();
        let serial = self
            .stream
            .as_ref()
            .is_some_and(|p| matches!(&p.endpoint, itinavis_local::transport::Endpoint::Serial(_)));
        let can_follow = self.has_files();
        let auto_files = self.auto_files;
        let grid = self.pointer.grid.clone();
        let spacing = f32::from(self.appearance.options.character_spacing) / 100.;
        let terminal_font = self.appearance.font();
        let (font_size, line_height) = self.appearance.metrics();
        let font_size = font_size.to_pixels(window.rem_size());
        let line_height = line_height.to_pixels(window.rem_size());
        let measure = canvas(
            move |bounds, window, _| {
                let fonts = window.text_system();
                let id = fonts.resolve_font(&terminal_font);
                let width = fonts
                    .ch_advance(id, font_size)
                    .map(f32::from)
                    .ok()
                    .filter(|w| *w > 0.)
                    .unwrap_or(f32::from(font_size) * 0.63)
                    * spacing;
                let height = f32::from(line_height);
                grid.set(pointer::Grid {
                    origin: bounds.origin,
                    width,
                    height,
                });
                if closed {
                    return;
                }
                let viewport = Dimensions::new(
                    (f32::from(bounds.size.width) / width) as u32,
                    (f32::from(bounds.size.height) / height) as u32,
                    0,
                );
                let (lines, columns) = (viewport.rows, viewport.cols);
                if (lines, columns) != (rows, cols) {
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |s, cx| {
                            if s.closed
                                || s.epoch != epoch
                                || s.parser.screen().size() == (lines, columns)
                            {
                                return;
                            }
                            s.parser
                                .screen_mut()
                                .set_resize_repaint(s.terminal.repaints_viewport_on_resize());
                            s.pointer.selected = Selection::resize_screen(
                                s.parser.screen_mut(),
                                lines,
                                columns,
                                s.pointer.selected,
                            );
                            s.display.invalidate();
                            s.refresh_search(true, cx);
                            if let Err(e) = s.terminal.resize(columns, lines) {
                                s.error = Some(e.to_string());
                            }
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let active = window.is_window_active() && focused;
        let output = self
            .display
            .view(
                screen,
                frame::CursorState::for_terminal(closed, active),
                &palette,
                self.pointer.selected,
                &self.appearance,
                window,
            )
            .relative()
            .child(measure)
            .children(self.search_marks(cx));
        self.display.animate(active, &self.appearance.options, cx);
        let screen = div()
            .id("terminal-screen")
            .relative()
            .test_support()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .px_3()
            .py_1()
            .track_focus(&self.focus)
            .key_context(INPUT_CONTEXT)
            .bg(rgb(palette.plain().background()))
            .text_color(rgb(palette.plain().foreground()))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::press))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e, win, cx| {
                    if s.pointer.anchor.is_some() {
                        s.release(e, win, cx);
                    }
                }),
            )
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::release))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::release))
            .on_mouse_move(cx.listener(Self::motion))
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(Self::pinch))
            .child(if closed {
                self.final_output(output, line_height).into_any_element()
            } else {
                output.flex_1().min_h_0().into_any_element()
            })
            .when_some(
                self.log_offer.filter(|_| !recording && !self.closed),
                |d, mode| d.child(self.logging_offer(mode, cx)),
            )
            .when(recording, |d| {
                d.child(
                    Button::new("term-stop-log")
                        .small()
                        .label(label("terminal.log.stop"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.recording = None;
                            cx.notify();
                        })),
                )
            })
            .when(self.closed, |d| {
                d.child(
                    div()
                        .id("terminal-session-end")
                        .test_support()
                        .max_h(rems(4.))
                        .overflow_y_scroll()
                        .child(self.session_end_message()),
                )
                .when(self.ssh_reconnect_tab(cx).is_some(), |d| {
                    d.child(
                        div()
                            .id("terminal-reconnect-hint")
                            .test_support()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("terminal.end.reconnect")),
                    )
                })
            })
            .children(self.ssh_log_controls(cx))
            .when_some(self.error.clone(), |d, e| d.child(e))
            .when(self.alerts.new_output, |d| {
                d.child(
                    div().absolute().bottom_2().right_3().child(
                        Button::new("term-new-output")
                            .small()
                            .label(label("terminal.options.output"))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|s, _, win, cx| {
                                s.parser.screen_mut().set_scrollback(0);
                                s.alerts.new_output = false;
                                s.focus.focus(win, cx);
                                cx.notify();
                            })),
                    ),
                )
            })
            .context_menu(move |menu, win, cx| {
                let copy = menu_owner.clone();
                let block = menu_owner.clone();
                let rows = menu_owner.clone();
                let paste = menu_owner.clone();
                let send_break = menu_owner.clone();
                let follow = menu_owner.clone();
                let mute = menu_owner.clone();
                let menu = menu
                    .scrollable(true)
                    .min_w((win.rem_size() * 23.).min(win.viewport_size().width - win.rem_size()))
                    .max_h((win.viewport_size().height - win.rem_size() * 2.75).max(px(64.)))
                    .item(
                        PopupMenuItem::new(label("terminal.options.mute"))
                            .checked(muted)
                            .on_click(move |_, _, cx| {
                                let _ = mute.update(cx, |s, cx| {
                                    s.alerts.muted = !s.alerts.muted;
                                    cx.notify();
                                });
                            }),
                    )
                    .when(can_follow, |m| {
                        m.item(
                            PopupMenuItem::new(label("terminal.layout.auto_files"))
                                .checked(auto_files)
                                .on_click(move |_, _, cx| {
                                    let _ = follow.update(cx, |s, cx| {
                                        if !s.locked() {
                                            s.auto_files = !s.auto_files;
                                            cx.notify();
                                        }
                                    });
                                }),
                        )
                    })
                    .item(
                        shortcut_item("common.copy", clipboard::COPY_SHORTCUT).on_click(
                            move |_, _, cx| {
                                let _ = copy.update(cx, |s, cx| s.copy(CopyMode::Normal, cx));
                            },
                        ),
                    )
                    .item(
                        shortcut_item("terminal.history.block_copy", "Ctrl+Shift+B")
                            .disabled(!selected)
                            .on_click(move |_, _, cx| {
                                let _ = block.update(cx, |s, cx| s.copy(CopyMode::Block, cx));
                            }),
                    )
                    .item(
                        PopupMenuItem::new(label("terminal.history.copy_rows"))
                            .icon(assets::IconName::Copy)
                            .on_click(move |_, _, cx| {
                                let _ = rows.update(cx, |s, cx| s.copy(CopyMode::ScreenRows, cx));
                            }),
                    )
                    .when(serial, |m| {
                        m.item(PopupMenuItem::new("Break").on_click(move |_, _, cx| {
                            let _ = send_break.update(cx, |s, cx| {
                                if s.locked() {
                                    return;
                                }
                                s.error = s.terminal.send_break().err().map(|e| e.to_string());
                                cx.notify();
                            });
                        }))
                    })
                    .item(
                        shortcut_item("terminal.paste.title", clipboard::PASTE_SHORTCUT).on_click(
                            move |_, win, cx| {
                                // Dismiss the popup before recording the dialog's return focus.
                                let paste = paste.clone();
                                win.defer(cx, move |win, cx| {
                                    let _ = paste.update(cx, |s, cx| s.paste(win, cx));
                                });
                            },
                        ),
                    );
                let shell = menu_owner.clone();
                let encodings = workspace
                    .upgrade()
                    .map(|w| w.read(cx).settings.terminal_encodings.clone())
                    .unwrap_or_default();
                let menu = menu.submenu(
                    format!("{} · {}", label("terminal.encoding.title"), encoding.name()),
                    win,
                    cx,
                    move |mut m, _, _| {
                        for id in encoding.choices(&encodings) {
                            let shell = shell.clone();
                            m = m.item(
                                PopupMenuItem::new(id.name())
                                    .checked(id == encoding)
                                    .on_click(move |_, _, cx| {
                                        let _ = shell.update(cx, |s, cx| {
                                            s.tab_encoding = Some(id);
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        m.scrollable(true)
                    },
                );
                let menu = Self::font_size_menu(menu, &menu_owner, menu_size, mac);
                let menu = Self::history_menu(menu, &menu_owner, alternate, mac);
                Self::log_menu(menu, &menu_owner, closed, recording, selected)
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(self.search.bar.clone().filter(|_| self.search.visible))
            .child(screen)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Directory, Path, Scheme, change_dir, palette};
    use gpui_kit::{TestAppContext, rgb};

    #[test]
    fn queries_reply_in_order_and_focus_reports_require_opt_in() {
        let mut p = vt100::Parser::new_with_callbacks(24, 80, 0, Directory::default());
        p.process(b"abc\x1b[5n\x1b[");
        p.process(b"6n\x1b[c\x1b[?1004h");
        assert_eq!(p.callbacks().replies, b"\x1b[0n\x1b[1;4R\x1b[?1;2c");
        assert!(p.callbacks().focus_events);
        p.process(b"\x1b[?1004l");
        assert!(!p.callbacks().focus_events);
    }

    #[test]
    fn foreign_osc_and_paste_controls_are_filtered() {
        let directory = Directory {
            host: Some("node".to_string()),
            ..Default::default()
        };
        let mut p = vt100::Parser::new_with_callbacks(24, 80, 0, directory);
        p.process(b"\x1b]7;file://other/tmp\x07");
        assert!(p.callbacks().path.is_none());
        p.process(b"\x1b]7;file://NODE/tmp\x07");
        assert_eq!(p.callbacks().path, Some("/tmp".into()));
        assert_eq!(
            super::clipboard_text("a\r\nb\r\x1b[201~\x00\t\u{009B}"),
            "a\nb\n[201~\t"
        );
    }

    #[test]
    fn key_profiles_encode_modifiers_and_console_keys() {
        use super::Emulation::*;
        for (name, profile, expected) in [
            ("ctrl-left", Xterm, b"\x1b[1;5D".as_slice()),
            ("shift-tab", Xterm256, b"\x1b[Z"),
            ("ctrl-c", Xterm, b"\x03"),
            ("ctrl-v", Xterm, b"\x16"),
            ("alt-f", Xterm256, b"\x1bf"),
            ("alt-left", Xterm256, b"\x1b[1;3D"),
            ("ctrl-space", Vt220, b"\0"),
            ("f3", Linux, b"\x1b[[C"),
            ("backspace", Vt100, b"\x08"),
        ] {
            let key = gpui_kit::Keystroke::parse(name).unwrap();
            assert_eq!(super::key_bytes(&key, false, profile).unwrap(), expected);
        }
    }

    #[test]
    fn option_keeps_meta_shortcuts_and_altgr_keeps_text() {
        for (binding, text, bytes) in [
            ("alt-f", "ƒ", b"\x1bf".as_slice()),
            ("alt-shift-b", "ı", b"\x1bB"),
            ("ctrl-alt-q", "@", b"@"),
        ] {
            let mut key = gpui_kit::Keystroke::parse(binding).unwrap();
            key.key_char = Some(text.into());
            assert_eq!(
                super::key_bytes(&key, false, super::Emulation::Xterm).unwrap(),
                bytes
            );
        }
    }

    #[test]
    fn desktop_shortcuts_are_never_encoded_even_if_the_platform_supplies_text() {
        for chord in [
            "cmd-c",
            "cmd-v",
            "cmd-t",
            "cmd-w",
            "cmd-n",
            "cmd-enter",
            "ctrl-cmd-space",
            "cmd-alt-f",
        ] {
            let mut key = gpui_kit::Keystroke::parse(chord).unwrap();
            key.key_char = Some("x".into());
            assert_eq!(
                super::key_bytes(&key, false, super::Emulation::Xterm),
                None,
                "{chord}"
            );
        }
    }

    #[test]
    fn f2_reaches_the_shell_in_both_cursor_modes() {
        let key = gpui_kit::Keystroke::parse("f2").unwrap();
        for application in [true, false] {
            assert_eq!(
                super::key_bytes(&key, application, super::Emulation::default()).unwrap(),
                b"\x1bOQ"
            );
        }
    }

    #[gpui_kit::test]
    fn terminal_theme_preserves_the_application_colors(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            for (fg, bg) in [(0x1b1c22, 0xf3f3f3), (0xf1f2f6, 0x202020)] {
                gpui_kit::component::Theme::update(cx, |theme| {
                    theme.colors.foreground = rgb(fg).into();
                    theme.colors.background = rgb(bg).into();
                });
                let plain = palette(Scheme::Theme, cx).plain();
                assert_eq!(plain.foreground(), fg);
                assert_eq!(plain.background(), bg);
            }
        });
    }

    #[test]
    fn paths_survive_chunk_boundaries_spaces_and_semicolons() {
        let mut p = vt100::Parser::new_with_callbacks(24, 80, 0, Directory::default());
        p.process(b"\x1b]7;file://node/a%20");
        p.process(b"b/c\x07");
        assert_eq!(p.callbacks_mut().path.take(), Some("/a b/c".into()));
        p.process(b"\x1b]777;itinavis;/tmp/a;b%20\x07");
        assert_eq!(p.callbacks_mut().path.take(), Some("/tmp/a;b%20".into()));
        p.process(b"\x1b]777;itinavis;/../../etc\x07");
        assert!(p.callbacks().path.is_none());
        assert_eq!(change_dir(Path::new("/a'b")).unwrap(), b"cd '/a'\\''b'\r");
        assert!(change_dir(Path::new("/x\ny")).is_none());
    }
}
