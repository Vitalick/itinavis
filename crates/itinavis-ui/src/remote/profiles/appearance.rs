//! The profile, defaults and bulk editors share the same color and font controls.
use super::*;
use crate::terminal::{
    Face, Keymap, Logging,
    design::{self, Design, Scope},
};
use gpui_kit::component::color_picker::{
    ColorPicker, ColorPickerEvent, ColorPickerState, ColorSelect,
};
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_terminal::PaletteOverrides;
use itinavis_ui_components::DropdownMenu;

pub(super) mod extras;
mod library;

type Color = Entity<ColorPickerState>;

impl Catalog {
    fn terminal_preferences(&self, session: &Live) -> Option<Preferences> {
        if let Some(id) = session.profile {
            return Some(self.profile(id)?.connection_prefs(&self.defaults));
        }
        let mut prefs = session.prefs.resolved(&self.defaults);
        prefs.font_size = session.prefs.font_size;
        prefs.server_font_size = self.defaults.font_size;
        Some(prefs)
    }

    pub(super) fn publish_terminal_appearance(&self, previous: &Self, cx: &mut App) {
        let windows = Workspace::workspaces(cx).collect::<Vec<_>>();
        for window in windows {
            let updates = window
                .read(cx)
                .files
                .values()
                .filter_map(|slot| {
                    let shell = slot.shell.as_ref()?;
                    let session = slot.session.as_ref()?;
                    let prefs = self.terminal_preferences(session)?;
                    let changed = previous.terminal_preferences(session).is_none_or(|old| {
                        old.terminal_font_size() != prefs.terminal_font_size()
                            || old.design(&window.read(cx).settings)
                                != prefs.design(&window.read(cx).settings)
                            || old.terminal_style.is_some() != prefs.terminal_style.is_some()
                            || old.font_family.is_some() != prefs.font_family.is_some()
                            || old.face != prefs.face
                    });
                    changed.then(|| (shell.clone(), prefs))
                })
                .collect::<Vec<_>>();
            for (shell, prefs) in updates {
                let settings = &window.read(cx).settings;
                let (scheme, appearance) = prefs.resolved_appearance(settings, cx);
                shell.update(cx, |s, cx| s.set_appearance(scheme, appearance, cx));
            }
        }
    }
}

impl ServerStore {
    /// An additional channel can reuse a connection that predates a profile edit.
    pub(in crate::remote) fn terminal_preferences(
        &self,
        session: &Live,
        cx: &App,
    ) -> Option<Preferences> {
        self.0.get()?.read(cx).data.terminal_preferences(session)
    }
}

impl Preferences {
    pub(in crate::remote) fn clear_appearance(&mut self) {
        self.terminal_profile = None;
        self.terminal_scheme = None;
        self.font_family = None;
        self.font_size = None;
        self.server_font_size = None;
        self.face = None;
        self.terminal_style = None;
        self.foreground = None;
        self.background = None;
        self.ansi_colors = None;
    }

    fn with_terminal_profile(&self, settings: &Settings) -> std::borrow::Cow<'_, Self> {
        let Some(design) = self
            .terminal_profile
            .as_ref()
            .and_then(|name| settings.terminal_profiles.get(name))
            .and_then(Option::as_ref)
        else {
            return std::borrow::Cow::Borrowed(self);
        };
        let mut p = self.clone();
        p.font_size.get_or_insert(design.size);
        p.font_family = p.font_family.or_else(|| design.family.clone());
        p.face.get_or_insert(design.style.face);
        p.terminal_style
            .get_or_insert_with(|| design.style.options.clone());
        if p.terminal_scheme.is_none() {
            p.terminal_scheme = Some(design.scheme.key().to_owned());
            p.foreground = p.foreground.or(design.style.colors.foreground);
            p.background = p.background.or(design.style.colors.background);
            p.ansi_colors = p.ansi_colors.or(design.style.colors.ansi);
        }
        std::borrow::Cow::Owned(p)
    }

    pub(super) fn design(&self, settings: &Settings) -> Design {
        self.with_terminal_profile(settings)
            .individual_design(settings)
    }

    fn individual_design(&self, settings: &Settings) -> Design {
        let mut current = Design::application(settings);
        if let Some(scheme) = self.scheme() {
            current.scheme = scheme;
            current.style.colors = PaletteOverrides::default();
        }
        let colors = &mut current.style.colors;
        colors.foreground = self.foreground.or(colors.foreground);
        colors.background = self.background.or(colors.background);
        colors.ansi = self.ansi_colors.or(colors.ansi);
        if let Some(family) = &self.font_family {
            current.family = Some(family.clone());
        }
        current.size = self
            .font_size
            .or(self.server_font_size)
            .unwrap_or(current.size);
        if let Some(face) = self.face {
            current.style.face = face;
        }
        if let Some(style) = &self.terminal_style {
            current.style.options = style.clone();
        }
        current
    }

    fn set_design(&mut self, before: &Design, next: Design) {
        if next.size != before.size {
            self.font_size = Some(next.size);
        }
        if next.family != before.family {
            self.font_family = next.family;
        }
        if next.style.face != before.style.face {
            self.face = Some(next.style.face);
        }
        if next.style.options != before.style.options {
            self.terminal_style = Some(next.style.options);
        }
        if next.scheme != before.scheme || next.style.colors != before.style.colors {
            let colors = next.style.colors;
            self.terminal_scheme = Some(next.scheme.key().to_owned());
            self.foreground = colors.foreground;
            self.background = colors.background;
            self.ansi_colors = colors.ansi;
            if let Some((fg, bg)) = next.scheme.custom_rgb() {
                self.terminal_scheme = Some(Scheme::Dark.key().to_owned());
                self.foreground = colors.foreground.or(Some(fg));
                self.background = colors.background.or(Some(bg));
            }
        }
    }

    fn terminal_font_size(&self) -> terminal::FontSize {
        terminal::FontSize::ssh(self.font_size, self.server_font_size)
    }

    pub(in crate::remote) fn resolved_appearance(
        &self,
        settings: &Settings,
        cx: &App,
    ) -> (Scheme, terminal::Appearance) {
        let prefs = self.with_terminal_profile(settings);
        let mut appearance = prefs.appearance(cx);
        appearance.inherit(settings, cx);
        if prefs.scheme().is_none() {
            appearance.inherit_colors(settings);
        }
        (prefs.scheme().unwrap_or(settings.scheme), appearance)
    }

    pub(in crate::remote) fn appearance(&self, cx: &App) -> terminal::Appearance {
        self.appearance_for_size(self.terminal_font_size(), cx)
    }

    fn appearance_for_size(&self, size: terminal::FontSize, cx: &App) -> terminal::Appearance {
        terminal::Appearance::new(
            self.font_family.as_deref(),
            size,
            self.face,
            PaletteOverrides {
                foreground: self.foreground,
                background: self.background,
                ansi: self.ansi_colors,
            },
            cx,
        )
        .with_options(self.terminal_style.as_ref())
    }
}

pub(super) struct ProfileAppearanceForm {
    terminal_profile: Option<String>,
    font: Field,
    size: Field,
    face: Option<Face>,
    options: Option<design::Options>,
    show_overrides: bool,
    pub(super) editor: Option<(Design, Entity<design::Editor>)>,
    logging: Option<Logging>,
    keymap: Option<Keymap>,
    nodelay: Option<bool>,
    compression: Option<bool>,
    address_family: Option<u8>,
    keepalive_max: Field,
    foreground: Color,
    background: Color,
    // Allocate the sixteen pickers only for profiles with a custom palette.
    ansi: Option<[Color; 16]>,
}

fn color(value: Option<u32>, win: &mut Window, cx: &mut Context<Manager>) -> Color {
    let field = cx.new(|cx| {
        let picker = ColorPickerState::new(win, cx);
        match value {
            Some(rgb_value) => picker.default_value(rgb(rgb_value)),
            None => picker,
        }
    });
    cx.subscribe_in(
        &field,
        win,
        |m, field, ColorPickerEvent::Change(value), win, cx| {
            // Terminal cells are opaque. Keep the picker in sync with what is saved.
            if let Some(value) = value
                && value.a != 1.
            {
                field.update(cx, |f, cx| {
                    f.set_value(rgb(terminal::packed(*value)), win, cx)
                });
            }
            m.error = None;
            cx.notify();
        },
    )
    .detach();
    field
}

impl ProfileAppearanceForm {
    pub(super) fn new(win: &mut Window, cx: &mut Context<Manager>) -> Self {
        let mut field = || {
            let f = cx.new(|cx| InputState::new(win, cx).placeholder(label("server.inherit")));
            cx.subscribe(&f, |m, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    m.error = None;
                    cx.notify();
                }
            })
            .detach();
            f
        };
        Self {
            terminal_profile: None,
            font: field(),
            size: field(),
            keepalive_max: field(),
            face: None,
            options: None,
            show_overrides: false,
            editor: None,
            logging: None,
            keymap: None,
            nodelay: None,
            compression: None,
            address_family: None,
            foreground: color(None, win, cx),
            background: color(None, win, cx),
            ansi: None,
        }
    }

    pub(super) fn load(&mut self, p: &Preferences, win: &mut Window, cx: &mut Context<Manager>) {
        self.terminal_profile.clone_from(&p.terminal_profile);
        self.face = p.face;
        self.options.clone_from(&p.terminal_style);
        self.logging = p.logging;
        self.keymap.clone_from(&p.keymap);
        self.compression = p.compression;
        self.nodelay = p.nodelay;
        self.address_family = p.address_family;
        self.keepalive_max.update(cx, |f, cx| {
            f.set_value(
                p.keepalive_max.map(|v| v.to_string()).unwrap_or_default(),
                win,
                cx,
            )
        });
        self.font.update(cx, |f, cx| {
            f.set_value(p.font_family.clone().unwrap_or_default(), win, cx)
        });
        self.size.update(cx, |f, cx| {
            f.set_value(
                p.font_size.map(|n| n.to_string()).unwrap_or_default(),
                win,
                cx,
            )
        });
        self.load_colors(p, win, cx);
    }

    pub(super) fn load_colors(
        &mut self,
        p: &Preferences,
        win: &mut Window,
        cx: &mut Context<Manager>,
    ) {
        for (field, value) in [
            (&self.foreground, p.foreground),
            (&self.background, p.background),
        ] {
            field.update(cx, |f, cx| match value {
                Some(v) => f.set_value(rgb(v), win, cx),
                None => f.clear_value(win, cx),
            });
        }
        self.ansi = p
            .ansi_colors
            .map(|palette| palette.map(|v| color(Some(v), win, cx)));
    }

    pub(super) fn draft(&self, scheme: &str, cx: &App) -> Preferences {
        let family = text(&self.font, cx);
        let size = text(&self.size, cx);
        let retries = text(&self.keepalive_max, cx);
        let read = |f: &Color| f.read(cx).value().map(terminal::packed);
        Preferences {
            terminal_profile: self.terminal_profile.clone(),
            terminal_scheme: (scheme != "server.inherit").then(|| scheme.to_owned()),
            font_family: (!family.is_empty()).then_some(family),
            font_size: (!size.is_empty()).then(|| size.parse().unwrap_or(0)),
            face: self.face,
            terminal_style: self.options.clone(),
            logging: self.logging,
            keymap: self.keymap.clone(),
            nodelay: self.nodelay,
            compression: self.compression,
            address_family: self.address_family,
            keepalive_max: (!retries.is_empty()).then(|| retries.parse().unwrap_or(u32::MAX)),
            foreground: read(&self.foreground),
            background: read(&self.background),
            ansi_colors: self
                .ansi
                .as_ref()
                .map(|colors| std::array::from_fn(|i| read(&colors[i]).unwrap_or_default())),
            ..Default::default()
        }
    }
}

impl Manager {
    fn copy_colors(&mut self, id: u64, win: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.store.read(cx).data.profile(id) else {
            return;
        };
        let colors = Preferences {
            terminal_scheme: p.prefs.terminal_scheme.clone(),
            foreground: p.prefs.foreground,
            background: p.prefs.background,
            ansi_colors: p.prefs.ansi_colors,
            ..Default::default()
        };
        self.apply_colors(&colors, win, cx);
    }

    fn apply_colors(&mut self, colors: &Preferences, win: &mut Window, cx: &mut Context<Self>) {
        let scheme = colors.scheme().map_or("server.inherit", Scheme::key);
        self.scheme
            .update(cx, |f, cx| f.set_selected_value(&scheme, win, cx));
        self.appearance.load_colors(colors, win, cx);
        if self.page == Page::Batch {
            self.changes.extend([
                "ssh.profile.scheme",
                "settings.style.text",
                "settings.style.background",
                "server.colors.ansi",
            ]);
        }
        cx.notify();
    }

    fn copy_colors_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let store = self.store.clone();
        let custom = |p: &Profile| {
            p.storage.is_none()
                && (p.prefs.foreground.is_some()
                    || p.prefs.background.is_some()
                    || p.prefs.ansi_colors.is_some())
        };
        let data = store.read(cx);
        Button::new("server-copy-colors")
            .small()
            .ghost()
            .label(label("server.copy_colors"))
            .disabled(data.busy || !data.data.profiles.iter().any(custom))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, cx| {
                let mut menu = menu.scrollable(true);
                for p in store.read(cx).data.profiles.iter().filter(|p| custom(p)) {
                    let name = if p.group.is_empty() {
                        p.name.clone()
                    } else {
                        format!("{} / {}", p.group, p.name)
                    };
                    let id = p.id;
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(name).on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |m, cx| m.copy_colors(id, win, cx));
                    }));
                }
                menu
            })
    }

    fn edit_design(&mut self, _: &ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.owner.upgrade() else {
            return;
        };
        let settings = &workspace.read(cx).settings;
        let draft = self.appearance.draft(value(&self.scheme, cx), cx);
        let current = if self.page == Page::Defaults {
            draft.design(settings)
        } else {
            draft
                .resolved(&self.store.read(cx).data.defaults)
                .design(settings)
        };

        let settings = settings.clone();
        let editor =
            cx.new(|cx| design::Editor::new(current.clone(), &settings, Scope::Server, win, cx));
        self.appearance.editor = Some((current, editor));
        cx.notify();
    }

    pub(super) fn finish_design(&mut self, apply: bool, win: &mut Window, cx: &mut Context<Self>) {
        if let Some((before, editor)) = self.appearance.editor.take()
            && apply
        {
            let (next, profiles) = editor.read(cx).snapshot();
            let mut draft = self.appearance.draft(value(&self.scheme, cx), cx);
            if let Some(name) = editor.read(cx).selected_server_profile() {
                draft.clear_appearance();
                draft.terminal_profile = Some(name.to_owned());
            } else {
                if draft
                    .terminal_profile
                    .as_ref()
                    .is_some_and(|name| !profiles.contains_key(name))
                {
                    draft.terminal_profile = None;
                }
                draft.set_design(&before, next);
            }
            self.load_design(&draft, win, cx);
            let _ = self.owner.update(cx, |w, cx| {
                if w.settings.terminal_profiles != profiles {
                    w.settings.terminal_profiles = profiles;
                    w.save_settings(cx);
                }
            });
        }
        cx.notify();
    }

    fn load_design(&mut self, draft: &Preferences, win: &mut Window, cx: &mut Context<Self>) {
        let scheme = draft.scheme().map_or("server.inherit", Scheme::key);
        self.scheme
            .update(cx, |f, cx| f.set_selected_value(&scheme, win, cx));
        self.appearance.load(draft, win, cx);
        self.error = None;
        cx.notify();
    }

    fn reset_design(&mut self, _: &ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        let p = self.appearance.draft("server.inherit", cx);
        let draft = Preferences {
            logging: p.logging,
            keymap: p.keymap,
            nodelay: p.nodelay,
            compression: p.compression,
            address_family: p.address_family,
            keepalive_max: p.keepalive_max,
            ..Default::default()
        };
        self.load_design(&draft, win, cx);
    }

    pub(super) fn appearance_rows(
        &self,
        row: impl Fn(&'static str, AnyElement) -> Div,
        busy: bool,
        cx: &Context<Self>,
    ) -> Div {
        let form = &self.appearance;
        let draft = form.draft(value(&self.scheme, cx), cx);
        let defaults = &self.store.read(cx).data.defaults;
        let (mut prefs, size) = if self.page == Page::Defaults {
            let size = terminal::FontSize::ssh(None, draft.font_size);
            (draft, size)
        } else {
            (
                draft.resolved(defaults),
                terminal::FontSize::ssh(draft.font_size, defaults.font_size),
            )
        };
        let owner = self.owner.upgrade();
        let settings = owner.as_ref().map(|w| &w.read(cx).settings);
        let mut size = size;
        if let Some(settings) = settings
            && prefs.terminal_profile.is_some()
        {
            prefs = prefs.with_terminal_profile(settings).into_owned();
            size = prefs.terminal_font_size();
        }
        let scheme = prefs
            .scheme()
            .or_else(|| settings.map(|s| s.scheme))
            .unwrap_or_default();
        let size = size.with_application(
            settings.map_or(terminal::FontSize::DEFAULT, |s| s.terminal_font_size),
        );
        if prefs.font_family.is_none() {
            prefs.font_family = settings.and_then(|s| s.terminal_font.clone());
        }
        let mut appearance = prefs.appearance_for_size(size, cx);
        if let Some(settings) = settings {
            appearance.inherit(settings, cx);
            if prefs.scheme().is_none() {
                appearance.inherit_colors(settings);
            }
        }
        let palette = appearance.palette(scheme, cx);
        let colors = palette.ansi_colors();
        let mut rows = div().flex().flex_col().flex_shrink_0().gap_1();
        if self.page != Page::Batch {
            let edit = "terminal.design.title";
            let inherit = "terminal.design.inherit";
            let overrides = "terminal.design.overrides";
            rows = rows.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        Button::new(edit)
                            .small()
                            .label(label(edit))
                            .disabled(busy)
                            .on_click(cx.listener(Self::edit_design)),
                    )
                    .child(
                        Button::new(inherit)
                            .small()
                            .ghost()
                            .label(label(inherit))
                            .disabled(busy)
                            .on_click(cx.listener(Self::reset_design)),
                    )
                    .child(
                        Button::new(overrides)
                            .small()
                            .ghost()
                            .label(label(overrides))
                            .selected(form.show_overrides)
                            .on_click(cx.listener(|m, _, _, cx| {
                                m.appearance.show_overrides = !m.appearance.show_overrides;
                                cx.notify();
                            })),
                    ),
            );
            if let Some(name) = &form.terminal_profile {
                rows = rows.child(div().text_sm().child(name.clone()));
            }
            if !form.show_overrides {
                return rows
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(size.description()),
                    )
                    .child(terminal::preview_with(&appearance, &palette, cx).max_h(rems(8.)));
            }
        }
        for (name, field) in [
            ("server.font.title", &form.font),
            ("server.font.size", &form.size),
        ] {
            if name == "server.font.size" && self.page != Page::Batch {
                if !text(field, cx).is_empty() {
                    let field = field.clone();
                    rows = rows.child(
                        Button::new("server-inherit-size")
                            .small()
                            .ghost()
                            .label(label("terminal.design.inherit_size"))
                            .on_click(cx.listener(move |_, _, win, cx| {
                                field.update(cx, |f, cx| f.set_value("", win, cx));
                                cx.notify();
                            })),
                    );
                }
                continue;
            }
            rows = rows.child(row(
                name,
                Input::new(field)
                    .id(name)
                    .small()
                    .aria_label(label(name))
                    .disabled(busy)
                    .into_any_element(),
            ));
        }
        rows = rows.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(size.description()),
        );
        rows = rows.child(row("server.font.style", self.face_editor(busy, cx)));
        if let Err(key) = prefs.validate() {
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(label(key)),
            );
        } else if prefs.font_family.is_some() && !appearance.uses_custom_font() {
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("server.font.fallback")),
            );
        }
        for (key, field) in [
            ("settings.style.text", &form.foreground),
            ("settings.style.background", &form.background),
        ] {
            let reset = field.clone();
            rows = rows.child(row(
                key,
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div().min_w_0().flex_1().child(
                            ColorSelect::new(field)
                                .small()
                                .featured_colors(colors.map(|c| rgb(c).into()).to_vec())
                                .placeholder(label("server.inherit"))
                                .accessibility_label(label(key)),
                        ),
                    )
                    .child(
                        Button::new(("reset-color", field.entity_id()))
                            .small()
                            .ghost()
                            .label(label("server.colors.reset_color"))
                            .disabled(busy || field.read(cx).value().is_none())
                            .on_click(cx.listener(move |_, _, win, cx| {
                                reset.update(cx, |f, cx| f.clear_value(win, cx));
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            ));
        }
        let custom = form.ansi.is_some();
        let mut ansi = div().flex().flex_col().gap_1();
        if let Some(slots) = &form.ansi {
            for (bank, group) in slots.chunks(8).enumerate() {
                ansi = ansi.child(div().flex().flex_wrap().gap_1().items_center().children(
                    group.iter().enumerate().map(|(slot, f)| {
                        let index = bank * 8 + slot;
                        ColorPicker::new(f)
                            .small()
                            .accessibility_label(format!("ANSI {index}"))
                            .label(index.to_string())
                    }),
                ));
            }
        }
        ansi = ansi.child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(
                    Button::new("server-ansi-toggle")
                        .small()
                        .label(label(if custom {
                            "server.colors.reset_ansi"
                        } else {
                            "server.colors.edit_ansi"
                        }))
                        .disabled(busy)
                        .on_click(cx.listener(move |m, _, win, cx| {
                            m.appearance.ansi =
                                (!custom).then(|| colors.map(|v| color(Some(v), win, cx)));
                            cx.notify();
                        })),
                )
                .child(self.copy_colors_menu(cx)),
        );
        rows.child(row("server.colors.ansi", ansi.into_any_element()))
            .child(self.palette_library(scheme, &palette, busy, cx))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("server.colors.hint")),
            )
            .child(terminal::preview_with(&appearance, &palette, cx).max_h(rems(10.)))
    }
}

pub(super) fn apply_changes(
    p: &mut Preferences,
    patch: &Preferences,
    fields: &BTreeSet<&str>,
    update: &mut impl FnMut(&'static str, String, String) -> bool,
) {
    let inherited = || label("server.inherit");
    let family = |name: &Option<String>| name.clone().unwrap_or_else(inherited);
    if update(
        "server.font.title",
        family(&p.font_family),
        family(&patch.font_family),
    ) {
        p.font_family.clone_from(&patch.font_family);
    }
    let size = |v: Option<u16>| v.map_or_else(inherited, |n| n.to_string());
    if update("server.font.size", size(p.font_size), size(patch.font_size)) {
        p.font_size = patch.font_size;
    }
    extras::apply_changes(p, patch, update);
    let hex = |v: Option<u32>| v.map_or_else(inherited, |v| format!("#{v:06X}"));
    for (key, current, next) in [
        ("settings.style.text", &mut p.foreground, patch.foreground),
        (
            "settings.style.background",
            &mut p.background,
            patch.background,
        ),
    ] {
        let next = next.filter(|_| fields.contains(key));
        if update(key, hex(*current), hex(next)) {
            *current = next;
        }
    }
    let palette = |colors: Option<[u32; 16]>| {
        colors.map_or_else(inherited, |a| a.map(|c| hex(Some(c))).join(" "))
    };
    let ansi = patch
        .ansi_colors
        .filter(|_| fields.contains("server.colors.ansi"));
    if update("server.colors.ansi", palette(p.ansi_colors), palette(ansi)) {
        p.ansi_colors = ansi;
    }
}

#[cfg(test)]
mod tests {
    use super::{Manager, Page, Preferences, Scheme, Store, apply_changes, editor};
    use crate::{Settings, Workspace, bind_keys, terminal::design};
    use gpui_kit::{AppContext, TestAppContext, WindowOptions, px, size, test::TestWindowExt};
    use itinavis_files::{LocalFiles, Location};
    use std::sync::Arc;

    #[test]
    fn editing_a_palette_preserves_font_inheritance_and_connection_options() {
        let settings = Settings::default();
        let defaults = Preferences {
            font_size: Some(19),
            ..Default::default()
        };
        let mut profile = Preferences {
            keepalive_secs: Some(15),
            ..Default::default()
        };
        let current = profile.resolved(&defaults).design(&settings);
        assert_eq!(current.size, 19);
        let mut edited = current.clone();
        edited.style.options.cursor = design::Cursor::Bar;
        edited.style.options.line_spacing = 130;
        edited.style.colors.background = Some(0x102030);
        profile.set_design(&current, edited.clone());
        assert_eq!(profile.font_size, None);
        assert_eq!(profile.keepalive_secs, Some(15));
        let saved = serde_json::to_string(&profile).unwrap();
        let restored: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.resolved(&defaults).design(&settings), edited);
        assert_eq!(
            restored
                .resolved(&Preferences {
                    font_size: Some(23),
                    ..defaults
                })
                .design(&settings)
                .size,
            23
        );
    }

    #[test]
    fn ssh_design_keeps_its_own_encoding_image_and_ansi_palette_after_reload() {
        use crate::terminal::encoding::Encoding;

        let settings = Settings::default();
        let defaults = Preferences::default();
        let mut profile = Preferences::default();
        let inherited = profile.design(&settings);
        let mut edited = inherited.clone();
        edited.family = Some("Liberation Mono".into());
        edited.size = 18;
        edited.style.options.image = Some(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/images/confirm-en.png"),
        );
        edited.style.options.cursor = design::Cursor::Bar;
        edited.style.options.encoding = Encoding::ShiftJis;
        edited.style.colors.ansi = Some(std::array::from_fn(|i| 0x112200 + i as u32));
        profile.set_design(&inherited, edited.clone());
        let saved = serde_json::to_vec(&profile).unwrap();
        let restored: Preferences = serde_json::from_slice(&saved).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.resolved(&defaults).design(&settings), edited);
        assert_eq!(defaults.design(&settings), inherited);
        assert_eq!(design::Design::application(&settings), inherited);
    }

    fn custom() -> Preferences {
        Preferences {
            font_family: Some("Consolas".into()),
            font_size: Some(19),
            foreground: Some(0xdfedfa),
            background: Some(0x030916),
            ansi_colors: Some(std::array::from_fn(|i| (i as u32) * 0x110102)),
            ..Default::default()
        }
    }

    #[test]
    fn terminal_font_size_keeps_the_profile_and_server_list_sources_distinct() {
        use crate::terminal::FontSize;
        let defaults = custom();
        let mut profile: super::Profile = serde_json::from_value(serde_json::json!({
            "id": 1, "name": "SSH", "group": "", "favorite": false,
            "host": "host.test", "port": 22, "user": "test", "private_key": "", "prefs": {}
        }))
        .unwrap();
        let inherited = profile.connection_prefs(&defaults);
        assert_eq!(
            inherited.terminal_font_size(),
            FontSize::ssh(None, Some(19))
        );
        assert!(
            serde_json::to_value(&inherited)
                .unwrap()
                .get("server_font_size")
                .is_none()
        );
        profile.prefs.font_size = Some(19);
        let explicit = profile.connection_prefs(&defaults);
        assert_eq!(explicit.terminal_font_size(), FontSize::ssh(Some(19), None));
        assert_ne!(
            explicit.terminal_font_size(),
            inherited.terminal_font_size()
        );
        profile.prefs.font_size = None;
        assert_eq!(
            profile
                .connection_prefs(&Preferences::default())
                .terminal_font_size(),
            FontSize::default()
        );
    }

    #[test]
    fn custom_defaults_are_inherited_but_builtins_start_with_their_own_colors() {
        let defaults = custom();
        let json = serde_json::to_string(&defaults).unwrap();
        assert_eq!(
            serde_json::from_str::<Preferences>(&json).unwrap(),
            defaults
        );
        assert_eq!(Preferences::default().resolved(&defaults), defaults);
        let mut current = Preferences {
            terminal_scheme: Some(Scheme::Light.key().into()),
            ..Default::default()
        };
        let resolved = current.resolved(&defaults);
        assert_eq!(resolved.font_family, defaults.font_family);
        assert_eq!(resolved.font_size, defaults.font_size);
        assert!(
            resolved.foreground.is_none()
                && resolved.background.is_none()
                && resolved.ansi_colors.is_none()
        );
        apply_changes(
            &mut current,
            &defaults,
            &["server.font.size", "settings.style.text"].into(),
            &mut |key, _, _| matches!(key, "server.font.size" | "settings.style.text"),
        );
        assert_eq!(current.font_size, defaults.font_size);
        assert_eq!(current.foreground, defaults.foreground);
        assert!(
            current.font_family.is_none()
                && current.background.is_none()
                && current.ansi_colors.is_none()
        );
        current.font_size = Some(97);
        assert_eq!(current.validate(), Err("server.font.size_error"));
        current.font_size = None;
        current.foreground = Some(0x1000000);
        assert_eq!(current.validate(), Err("server.colors.rgb_error"));
        current.font_family = Some("name\nline".into());
        assert_eq!(current.validate(), Err("server.font.error"));
    }

    async fn test_window(
        cx: &mut TestAppContext,
        path: &std::path::Path,
    ) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: path.into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                bind_keys(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(WindowOptions::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(folder, win, cx))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(1450.), px(2050.)));
        (window, workspace)
    }

    #[gpui_kit::test]
    async fn ssh_design_reuses_one_dialog_and_respects_cancel(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profiles.json");
        let (window, workspace) = test_window(cx, temp.path()).await;
        let form = cx
            .update_window(window, |_, win, cx| {
                let store = Store::open(Ok(path), cx);
                workspace.update(cx, |w, cx| {
                    Manager::dialog(store, w.active, Page::Options, None, win, cx)
                })
            })
            .unwrap();
        cx.run_until_parked();
        let click = |cx: &mut TestAppContext, key: &'static str| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.find_all("surface").len(), 1);
                assert!(win.find(key).visible(), "{key}");
                win.click(key, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        for action in ["design-cancel", "design-apply"] {
            click(cx, "terminal.design.title");
            click(cx, "design-profile-0");
            click(cx, "terminal.design.bright_bold");
            click(cx, action);
            cx.update(|cx| {
                let p = form.read(cx).profile(cx).prefs;
                assert_eq!(
                    p.foreground,
                    if action == "design-apply" {
                        Some(0x000000)
                    } else {
                        None
                    }
                );
                assert_eq!(
                    p.terminal_style.is_some_and(|s| s.text.bright_bold),
                    action == "design-apply"
                );
                assert!(p.font_size.is_none());
            });
        }
        click(cx, "terminal.design.inherit");
        cx.update(|cx| assert_eq!(form.read(cx).profile(cx).prefs, Preferences::default()));
    }

    #[gpui_kit::test]
    async fn edit_terminal_and_transport_in_a_v1_profile_without_new_fields(
        cx: &mut TestAppContext,
    ) {
        use crate::terminal::{Face, Logging};
        use gpui_kit::{ScrollDelta, point};
        use itinavis::label;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profiles.json");
        let original = r#"{"version":1,"profiles":[{"id":123,"name":"Old","group":"Lab","favorite":true,
            "host":"old.test","port":2222,"user":"me","private_key":"","prefs":{"scrollback":42}}],
            "groups":["Lab"],"defaults":{},"recent":[123],"alphabetic":false}"#;
        std::fs::write(&path, original).unwrap();
        let before = super::catalog::load(&path).unwrap();
        assert!(before.palettes.is_empty());
        let old = &before.profiles[0].prefs;
        assert_eq!(
            old,
            &Preferences {
                scrollback: Some(42),
                ..Default::default()
            }
        );
        let (window, workspace) = test_window(cx, temp.path()).await;
        let store = cx.update(|cx| Store::open(Ok(path.clone()), cx));
        cx.run_until_parked();
        let form = cx
            .update_window(window, |_, win, cx| {
                workspace.update(cx, |w, cx| {
                    Manager::dialog(store, w.active, Page::Account, Some(123), win, cx)
                })
            })
            .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(&form.read(cx).profile(cx).prefs, old));
        let click = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find(id).visible(), "{id}");
                win.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let choose = |cx: &mut TestAppContext, id, item: &str| {
            click(cx, id);
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let mut menu = win.within("popup-menu");
                let action = menu.find_by_label(item);
                menu.click(action.path().last().unwrap().clone(), cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        click(cx, "server.options");
        click(cx, "terminal.design.overrides");
        choose(cx, "server-face-weight", &label("server.font.bold"));
        click(cx, "server.font.italic");
        click(cx, "server.font.strike");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.scroll(
                "server-fields",
                ScrollDelta::Pixels(point(px(0.), px(-1300.))),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        click(cx, "server-add-key");
        choose(cx, "server-key-target-backspace", "HOME");
        choose(cx, "server.terminal.logging", &label("terminal.log.text"));
        click(cx, "server.transport.keepalive_max");
        cx.update_window(window, |_, win, cx| win.input("8", cx))
            .unwrap();
        cx.run_until_parked();
        choose(cx, "server.transport.ip_family", "IPv4");
        choose(
            cx,
            "server.transport.nodelay",
            &label("server.transport.option_off"),
        );
        choose(
            cx,
            "server.transport.compression",
            &label("server.transport.option_on"),
        );
        let mut expected = before.clone();
        let p = &mut expected.profiles[0].prefs;
        p.face = Some(Face {
            weight: 700,
            italic: true,
            strike: true,
            underline: false,
        });
        p.logging = Some(Logging::Text);
        p.keymap
            .get_or_insert_default()
            .bindings
            .insert("backspace".into(), "home".into());
        p.keepalive_max = Some(8);
        p.address_family = Some(4);
        p.nodelay = Some(false);
        p.compression = Some(true);
        cx.update(|cx| assert_eq!(&form.read(cx).profile(cx).prefs, p));
        click(cx, "ssh-save");
        assert_eq!(super::catalog::load(&path).unwrap(), expected);
    }

    #[gpui_kit::test]
    async fn save_and_use_a_named_palette_across_editor_restarts(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profiles.json");
        let (window, workspace) = test_window(cx, temp.path()).await;
        let open = |cx: &mut TestAppContext| {
            let form = cx
                .update_window(window, |_, win, cx| {
                    let store = Store::open(Ok(path.clone()), cx);
                    workspace.update(cx, |w, cx| {
                        Manager::dialog(store, w.active, Page::Options, None, win, cx)
                    })
                })
                .unwrap();
            cx.run_until_parked();
            form
        };
        let click = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                match id {
                    "save-palette" => win.within(("dialog-instance", 1usize)).click("ok", cx),
                    "delete-palette" => win.within(("dialog-instance", 3usize)).click("ok", cx),
                    id => win.click(id, cx),
                }
            })
            .unwrap();
            cx.run_until_parked();
        };
        let form = open(cx);
        cx.update_window(window, |_, win, cx| {
            form.update(cx, |m, cx| {
                m.set_prefs(&custom(), win, cx);
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        click(cx, "terminal.design.overrides");
        click(cx, "server-palette-save");
        click(cx, "server-palette-name");
        cx.update_window(window, |_, win, cx| win.input("Indigo", cx))
            .unwrap();
        cx.run_until_parked();
        click(cx, "save-palette");
        let catalog = super::catalog::load(&path).unwrap();
        assert_eq!(
            catalog.palettes["Indigo"].ansi,
            custom().ansi_colors.unwrap()
        );
        assert!(catalog.profiles.is_empty());
        cx.update_window(window, |_, win, cx| {
            form.update(cx, |m, cx| {
                assert_eq!(m.profile(cx).prefs, custom());
                m.close_form(win, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        let form = open(cx);
        click(cx, "terminal.design.overrides");
        click(cx, "server-palettes");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press("down", cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            form.update(cx, |m, cx| {
                let p = m.profile(cx).prefs;
                let palette = p.appearance(cx).palette(p.scheme().unwrap(), cx);
                assert_eq!(palette.ansi_colors(), custom().ansi_colors.unwrap());
                assert_eq!(palette.plain().background(), custom().background.unwrap());
                assert!(p.font_size.is_none());
                m.edit_palette(Some("Indigo".to_owned()), None, win, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        click(cx, "delete-palette");
        assert!(super::catalog::load(&path).unwrap().palettes.is_empty());
        cx.update(|cx| {
            assert_eq!(
                form.read(cx).profile(cx).prefs.ansi_colors,
                custom().ansi_colors
            )
        });
    }

    #[gpui_kit::test]
    async fn profile_editor_previews_resets_and_round_trips_custom_colors(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profiles.json");
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                bind_keys(cx);
                gpui_kit::open_window(WindowOptions::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(folder, win, cx))
                })
            })
            .await
            .unwrap();
        let form = cx
            .update_window(window, |_, win, cx| {
                let store = Store::open(Ok(path), cx);
                workspace.update(cx, |w, cx| {
                    Manager::dialog(store, w.active, Page::Options, None, win, cx)
                })
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            form.update(cx, |m, cx| {
                m.set_prefs(&custom(), win, cx);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            form.update(cx, |m, cx| {
                let prefs = m.profile(cx).prefs;
                assert_eq!(prefs, custom());
                let palette = prefs.appearance(cx).palette(Scheme::Dark, cx);
                assert_eq!(palette.plain().background(), prefs.background.unwrap());
                assert_eq!(palette.ansi_colors(), prefs.ansi_colors.unwrap());
                let mut source = m.profile(cx);
                source.name = "Preset".into();
                source.host = "preset.test".into();
                let source_id = source.id;
                m.store
                    .update(cx, |store, _| store.data.profiles.push(source.clone()));
                m.appearance
                    .size
                    .update(cx, |f, cx| f.set_value("invalid", win, cx));
                assert_eq!(
                    m.profile(cx).prefs.validate(),
                    Err("server.font.size_error")
                );
                m.set_prefs(&Preferences::default(), win, cx);
                assert_eq!(m.profile(cx).prefs, Preferences::default());
                m.copy_colors(source_id, win, cx);
                let copied = m.profile(cx).prefs;
                assert_eq!(copied.foreground, prefs.foreground);
                assert_eq!(copied.background, prefs.background);
                assert_eq!(copied.ansi_colors, prefs.ansi_colors);
                assert_eq!(copied.font_family, None);
                assert_eq!(copied.font_size, None);
                let mut preset = source.clone();
                preset.prefs = Preferences {
                    terminal_scheme: Some(Scheme::Light.key().into()),
                    ..Default::default()
                };
                let report =
                    editor::apply_changes(&mut source, &preset, &["server.font.title"].into());
                assert_eq!(report.len(), 1);
                assert_eq!(source.prefs.ansi_colors, prefs.ansi_colors);
                let report =
                    editor::apply_changes(&mut source, &preset, &["ssh.profile.scheme"].into());
                assert_eq!(report.len(), 4);
                assert_eq!(source.prefs.ansi_colors, None);
                assert_eq!(source.prefs.foreground, None);
                assert_eq!(source.prefs.background, None);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("ssh.profile.scheme", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.press("down", cx);
            win.press("down", cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, _, cx| {
            let prefs = form.read(cx).profile(cx).prefs;
            assert_eq!(prefs.scheme(), Some(Scheme::Light));
            assert_eq!(prefs.ansi_colors, None);
            assert_eq!(prefs.foreground, None);
            assert_eq!(prefs.background, None);
        })
        .unwrap();
    }
}
