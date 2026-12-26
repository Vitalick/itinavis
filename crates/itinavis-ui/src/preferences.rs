//! Modal settings editor. Only a successful Apply or OK publishes the draft.
mod associations;
mod encodings;
mod extras;
mod file_options;
use encodings::TerminalPage;
pub(crate) use file_options::initial_design;
mod icons;
mod pages;
mod plugins;
mod portability;
pub(crate) use portability::write_server_backup;
mod samples;
mod start_folders;
mod text_editor;
mod transfers;
mod viewers;
use pages::Field;
#[cfg(test)]
mod tests;
use super::*;
use crate::controls::{Radio, RadioGroup};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use itinavis_files_ui::PaneOptions;
use terminal::{ScrollSpeed, design};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    General,
    Plugins,
    PluginOptions,
    Bars,
    Startup,
    Tabs,
    Listing,
    Icons,
    Selection,
    Marking,
    Navigation,
    Drives,
    Files,
    Associations,
    Columns,
    Transfers,
    Servers,
    Import,
    Terminal,
    TextEditor,
}

impl Section {
    const TERMINAL_FONT_FIELDS: &[&str] = &[
        "terminal.design.font",
        "terminal.options.font",
        "terminal.font_size.title",
        "terminal.design.weight",
        "terminal.design.style",
        "terminal.design.italic",
        "terminal.design.underline",
        "terminal.design.strike",
        "terminal.design.smooth",
        "editor.appearance.ligatures",
        "terminal.design.spacing",
        "terminal.design.characters",
        "terminal.design.lines",
    ];

    const GROUPS: [(&'static str, &'static [Self]); 4] = [
        (
            "settings.sections.workspace",
            &[
                Self::General,
                Self::Startup,
                Self::Terminal,
                Self::TextEditor,
                Self::Tabs,
                Self::Bars,
            ],
        ),
        (
            "settings.sections.panes",
            &[
                Self::Listing,
                Self::Icons,
                Self::Selection,
                Self::Columns,
                Self::Marking,
                Self::Navigation,
                Self::Drives,
            ],
        ),
        (
            "settings.sections.extensions",
            &[Self::Plugins, Self::PluginOptions],
        ),
        (
            "settings.sections.tools",
            &[
                Self::Files,
                Self::Associations,
                Self::Transfers,
                Self::Servers,
                Self::Import,
            ],
        ),
    ];

    fn icon(self) -> assets::IconName {
        use assets::IconName as Icon;
        match self {
            Self::General => Icon::Settings,
            Self::Startup => Icon::Power,
            Self::Terminal => Icon::SquareTerminal,
            Self::TextEditor => Icon::Pencil,
            Self::Tabs => Icon::Keyboard,
            Self::Bars => Icon::PanelTop,
            Self::Listing => Icon::List,
            Self::Icons => Icon::LayoutGrid,
            Self::Columns => Icon::Columns3,
            Self::Navigation => Icon::FolderOpen,
            Self::Drives => Icon::HardDrive,
            Self::Selection => Icon::MousePointer,
            Self::Marking => Icon::Mouse,
            Self::Plugins => Icon::Puzzle,
            Self::PluginOptions => Icon::SlidersHorizontal,
            Self::Files => Icon::Eye,
            Self::Associations => Icon::ExternalLink,
            Self::Transfers => Icon::ArrowRightLeft,
            Self::Servers => Icon::Server,
            Self::Import => Icon::FileInput,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::General => "settings.general",
            Self::Plugins => "plugins.status",
            Self::PluginOptions => "plugins.options",
            Self::Bars => "toolbar.title",
            Self::Columns => "columns.list",
            Self::Transfers => "settings.sections.transfer",
            Self::Servers => "ssh.sidebar.manager",
            Self::Import => "import.settings",
            Self::Startup => "startup.view",
            Self::Tabs => "settings.sections.tabs",
            Self::Listing => "files.list",
            Self::Icons => "settings.sections.icons",
            Self::Selection => "settings.selection",
            Self::Marking => "settings.sections.marking",
            Self::Navigation => "settings.sections.navigation",
            Self::Drives => "settings.sections.drives",
            Self::Files => "settings.sections.files",
            Self::Associations => "associations.editor",
            Self::Terminal => "settings.sections.terminal",
            Self::TextEditor => "editor.appearance.title",
        }
    }

    fn scoped(self) -> bool {
        matches!(
            self,
            Self::Listing
                | Self::Icons
                | Self::Selection
                | Self::Marking
                | Self::Navigation
                | Self::Drives
                | Self::Columns
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Cursor,
    Marked,
    Both,
}

struct Preferences {
    transfer_notice: Option<String>,
    pending_import: portability::Pending,
    owner: WeakEntity<Workspace>,
    draft: Settings,
    terminal_design: Option<Entity<design::Editor>>,
    editor_controls: Option<text_editor::EditorControls>,
    viewer_picker: Option<crate::text_font::FontPicker>,
    terminal_page: TerminalPage,
    scroll_speed: Entity<SliderState>,
    original: Option<Vec<u8>>,
    patterns: BTreeMap<&'static str, Entity<InputState>>,
    profiles: BTreeMap<u64, String>,
    startup_paths: [Entity<InputState>; 2],
    search: Entity<InputState>,
    navigation_scroll: ScrollHandle,
    reveal_section: bool,
    default_ssh_user: Entity<InputState>,
    default_ssh_key: Entity<InputState>,
    icon_pattern: Entity<InputState>,
    plugins: plugins::Plugins,
    associations: Entity<associations::Editor>,
    section: Section,
    selected_bar: crate::menus::Bar,
    pane: PaneId,
    current: bool,
    role: Role,
    reset_layout: bool,
    session: Option<Entity<Shell>>,
    update_session: bool,
    error: Option<String>,
}

impl Preferences {
    fn terminal_design(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<design::Editor> {
        self.terminal_design
            .get_or_insert_with(|| {
                let d = design::Design::application(&self.draft);
                cx.new(|cx| design::Editor::new(d, &self.draft, design::Scope::Settings, win, cx))
            })
            .clone()
    }

    fn collect_terminal_design(&mut self, cx: &App) {
        if let Some(editor) = &self.terminal_design {
            let (design, profiles) = editor.read(cx).snapshot();
            design.apply(&mut self.draft);
            self.draft.terminal_profiles = profiles;
        }
    }

    fn sync_scroll_speed(&self, win: &mut Window, cx: &mut Context<Self>) {
        let percent = self.draft.terminal_scroll_speed.percent();
        self.scroll_speed.update(cx, |slider, cx| {
            slider.set_value(f32::from(percent), win, cx);
        });
    }

    fn options(&self) -> PaneOptions {
        if self.current {
            self.draft.pane_options(self.pane)
        } else {
            self.draft.options
        }
    }

    fn edit(&mut self, edit: impl Fn(&mut PaneOptions)) {
        self.draft
            .edit_panes(self.current.then_some(self.pane), edit);
    }

    fn set_listing(&mut self, layout: itinavis_files_ui::FileLayout, brief: bool) {
        self.draft
            .edit_columns(self.current.then_some(self.pane), |columns| {
                for fields in [&mut columns.local, &mut columns.remote] {
                    fields.layout = layout;
                    fields.brief = brief;
                }
            });
    }

    fn preview(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        gpui_kit::component::set_locale(self.draft.language);
        self.draft.appearance.apply(win, cx);
        self.plugins.localize(win, cx);
        self.search.update(cx, |input, cx| {
            input.set_placeholder(label("settings.search"), win, cx);
            input.set_value("", win, cx);
        });
        cx.refresh_windows();
    }

    fn reset(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let defaults = Settings::default();
        let options = defaults.options;
        match self.section {
            Section::General => {
                self.draft.language = defaults.language;
                self.draft.appearance = defaults.appearance;
                self.preview(win, cx);
            }
            Section::Startup => {
                self.draft.startup = defaults.startup;
                self.draft.startup_folders = defaults.startup_folders;
                for field in &self.startup_paths {
                    field.update(cx, |input, cx| input.set_value("", win, cx));
                }
                self.draft.restore_layout = defaults.restore_layout;
                self.draft.startup_profile = None;
                self.draft.ask_at_start = false;
                self.reset_layout = false;
            }
            Section::Tabs => {
                self.draft.show_tabs = defaults.show_tabs;
                self.draft.tab_bar = defaults.tab_bar;
                self.draft.legacy_pane_keys = defaults.legacy_pane_keys;
                self.draft.confirm_close_tab = defaults.confirm_close_tab;
                self.draft.confirm_close_window = defaults.confirm_close_window;
                self.draft.confirm_quit = defaults.confirm_quit;
                self.draft.confirm_saved_broadcast = defaults.confirm_saved_broadcast;
            }
            Section::Listing => {
                self.set_listing(defaults.columns.local.layout, defaults.columns.local.brief);
                self.edit(|p| {
                    p.design = options.design;
                    p.compact = options.compact;
                    p.brackets = options.brackets;
                    p.show_dots = options.show_dots;
                    p.trailing_separator = options.trailing_separator;
                    p.show_hidden = options.show_hidden;
                    p.show_system = options.show_system;
                    p.selection.dim_hidden = options.selection.dim_hidden;
                    p.exact_bytes = options.exact_bytes;
                });
            }
            Section::Icons => {
                self.edit(|p| {
                    p.icons = options.icons;
                    p.hidden_overlay = options.hidden_overlay;
                });
                if !self.current {
                    self.draft.icon_rules.clear();
                    self.icon_pattern
                        .update(cx, |input, cx| input.set_value("", win, cx));
                }
            }
            Section::Marking => self.edit(|p| {
                p.right_button_marks = options.right_button_marks;
                p.system_context_menu = options.system_context_menu;
                p.folder_space = options.folder_space;
                p.auto_measure_remote = options.auto_measure_remote;
            }),
            Section::Selection => self.edit(|p| {
                p.selection.cursor = options.selection.cursor;
                p.selection.marked = options.selection.marked;
                p.selection.both = options.selection.both;
            }),
            Section::Navigation => self.edit(|p| {
                p.navigation = options.navigation;
                p.parent_at_root = options.parent_at_root;
                p.left_to_root = options.left_to_root;
                p.show_path = options.show_path;
                p.breadcrumbs = options.breadcrumbs;
                p.status_bar = options.status_bar;
                p.status_fields = options.status_fields;
            }),
            Section::Drives => self.edit(|p| {
                p.drive_bar = options.drive_bar;
                p.drive_labels = options.drive_labels;
                p.drive_selector = options.drive_selector;
                p.always_root = options.always_root;
            }),
            Section::TextEditor => {
                self.draft.editor = defaults.editor;
                self.editor_controls = None;
            }
            Section::Files => {
                self.viewer_picker = None;
                let external = self.draft.viewers.external;
                self.draft.viewers = defaults.viewers;
                self.draft.viewers.external = external;
                for rule in &self.draft.viewers.formats {
                    if let Some(input) = self.patterns.get(rule.kind.name()) {
                        input.update(cx, |field, cx| {
                            field.set_value(rule.patterns.clone(), win, cx)
                        });
                    }
                }
            }
            Section::Servers => {
                for field in [&self.default_ssh_user, &self.default_ssh_key] {
                    field.update(cx, |input, cx| input.set_value("", win, cx));
                }
            }
            Section::Import | Section::Plugins | Section::Associations => (),
            Section::PluginOptions => self.plugins.reset(win, cx),
            Section::Bars => {
                let commands = std::mem::take(&mut self.draft.bars.commands);
                self.draft.bars = defaults.bars;
                self.draft.bars.commands = commands;
                self.draft.buttons = defaults.buttons;
                self.draft.command = defaults.command;
            }
            Section::Transfers => {
                self.draft.serial = defaults.serial;
                self.draft.transfer = defaults.transfer;
            }
            Section::Columns => {
                self.edit(|p| p.column_header = options.column_header);
                self.draft
                    .edit_columns(self.current.then_some(self.pane), |o| {
                        *o = Default::default()
                    });
            }
            Section::Terminal => {
                self.draft.scheme = defaults.scheme;
                self.draft.terminal_font = None;
                self.draft.terminal_style = Default::default();
                self.draft.terminal_encodings = defaults.terminal_encodings;
                self.draft.terminal_font_size = defaults.terminal_font_size;
                self.terminal_design = None;
                self.draft.terminal_bell = defaults.terminal_bell;
                self.draft.terminal_scroll_speed = defaults.terminal_scroll_speed;
                self.sync_scroll_speed(win, cx);
                self.update_session = false;
            }
        }
    }

    fn apply(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        self.collect_terminal_design(cx);
        let Some(owner) = self.owner.upgrade() else {
            return false;
        };
        if self.original != serde_json::to_vec(&owner.read(cx).settings).ok() {
            self.error = Some(label("settings.stale"));
            cx.notify();
            return false;
        }
        let user = self.default_ssh_user.read(cx).value().trim().to_owned();
        let key = self.default_ssh_key.read(cx).value().to_string();
        if let Err(message) = remote::validate_ssh_defaults(&user, &key) {
            self.error = Some(label(message));
            cx.notify();
            return false;
        }
        self.draft.default_ssh_user = user;
        self.draft.default_ssh_key = key;
        if !self.save_startup_paths(cx) {
            return false;
        }
        if owner.read(cx).settings.startup != self.draft.startup
            || owner.read(cx).settings.opening() != self.draft.opening()
        {
            self.draft.configured = true;
        }
        self.collect_patterns(cx);
        let pending = match self.associations.read(cx).prepare(win, cx) {
            Ok(pending) => pending,
            Err(error) => {
                self.search
                    .update(cx, |input, cx| input.set_value("", win, cx));
                self.section = Section::Associations;
                self.error = Some(error);
                cx.notify();
                return false;
            }
        };
        let save_app = || self.pending_import.save_with(|| self.draft.save());
        if let Err(mut error) = self.plugins.save(save_app, cx) {
            if let Some(pending) = pending
                && let Err(rollback) = pending.restore()
            {
                error.push_str(&format!(" · {} · {rollback}", label("associations.failed")));
            }
            self.error = Some(error);
            cx.notify();
            return false;
        }
        if let Some(servers) = self.pending_import.servers.take() {
            self.profiles = servers.publish(&owner, cx);
        }
        self.pending_import.keys = None;
        if let Some(pending) = pending {
            self.associations
                .update(cx, |editor, _| editor.accept(pending));
        }
        owner.update(cx, |w, cx| {
            let save_layout =
                (self.reset_layout || !w.settings.restore_layout) && self.draft.restore_layout;
            if save_layout {
                w.layout_startup = self.draft.startup;
            }
            w.publish_settings(self.draft.clone(), cx);
            self.original = serde_json::to_vec(&self.draft).ok();
            w.schedule_transfers(win, cx);
            if self.update_session
                && let Some(shell) = &self.session
            {
                let design = terminal::design::Design::application(&self.draft);
                shell.update(cx, |s, cx| s.apply_design(&design, cx));
            }
            if self.reset_layout && !w.groups.is_empty() {
                w.reset_layout(cx);
                w.placement = None;
            }
            if save_layout {
                w.save_layout(cx);
            }
            cx.notify();
        });
        self.error = None;
        self.transfer_notice = None;
        self.reset_layout = false;
        if let Some(editor) = &self.terminal_design {
            editor.update(cx, |e, cx| e.applied(cx));
        }
        self.update_session = false;
        cx.notify();
        true
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_3()
            .gap_2()
            .flex_wrap()
            .justify_end()
            .child(self.portability(cx))
            .child(div().flex_1())
            .child(
                Button::new("cancel")
                    .label(label("common.cancel"))
                    .on_click(|_, win, cx| win.close_dialog(cx)),
            )
            .child(
                Button::new("apply")
                    .label(label("common.apply"))
                    .on_click(cx.listener(|form, _, win, cx| {
                        form.apply(win, cx);
                    })),
            )
            .child(
                Button::new("ok")
                    .primary()
                    .label(label("common.ok"))
                    .on_click(cx.listener(|form, _, win, cx| {
                        if form.apply(win, cx) {
                            win.close_dialog(cx);
                        }
                    })),
            )
    }
}

impl Render for Preferences {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = win.viewport_size().height < win.rem_size() * 40.;
        // The sidebar must accommodate all four headings before the rest of
        // the dialog needs its compact layout.
        let compact_navigation = win.viewport_size().height < win.rem_size() * 52.;
        let narrow = win.viewport_size().width < win.rem_size() * 60.;
        let query = self.search.read(cx).value().trim().to_lowercase();
        let lang = self.language(cx);
        let plugin_query = if [
            "settings.sections.extensions",
            "plugins.status",
            "plugins.options",
        ]
        .iter()
        .any(|key| label(key).to_lowercase().contains(&query))
        {
            ""
        } else {
            query.as_str()
        };
        let mut pages = Vec::new();
        for (group, sections) in Section::GROUPS {
            for &section in sections {
                if !section.visible() {
                    continue;
                }
                if section.plugin_page() {
                    // The list and the detail form are peer pages. A search
                    // by either title must still allow opening the other one.
                    if plugin_query.is_empty() || section.contains_plugin(lang, plugin_query) {
                        pages.push((group, section, Vec::new()));
                    }
                    continue;
                }
                if query.is_empty() && section != self.section {
                    pages.push((group, section, Vec::new()));
                    continue;
                }
                let mut fields = self.fields(section, cx);
                if !query.is_empty()
                    && !label(group).to_lowercase().contains(&query)
                    && !label(section.key()).to_lowercase().contains(&query)
                {
                    if match section {
                        Section::TextEditor => [
                            "editor.appearance.font",
                            "editor.appearance.string",
                            "editor.appearance.keyword",
                            "editor.appearance.comment",
                            "terminal.design.colors",
                            "terminal.design.background",
                            "terminal.design.selection",
                            "terminal.design.text",
                            "terminal.design.lines",
                            "terminal.design.weight",
                            "terminal.design.italic",
                            "terminal.font_size.title",
                            "editor.appearance.ligatures",
                        ]
                        .iter()
                        .any(|k| label(k).to_lowercase().contains(&query)),
                        Section::Files => [
                            "editor.appearance.viewer_font",
                            "editor.appearance.ligatures",
                        ]
                        .iter()
                        .any(|k| label(k).to_lowercase().contains(&query)),
                        _ => false,
                    } {
                        pages.push((group, section, fields));
                        continue;
                    }
                    if section == Section::Terminal
                        && [
                            "terminal.encoding.title",
                            "terminal.design.title",
                            "terminal.colors.title",
                            "terminal.design.palette",
                            "terminal.design.cursor",
                            "terminal.design.background",
                        ]
                        .iter()
                        .chain(Section::TERMINAL_FONT_FIELDS)
                        .any(|key| label(key).to_lowercase().contains(&query))
                    {
                        fields.clear();
                        pages.push((group, section, fields));
                        continue;
                    }
                    if !fields.iter().any(|field| field.matches(&query)) {
                        continue;
                    }
                    // A style is ambiguous without its cursor/mark role.
                    if section != Section::Selection {
                        fields.retain(|field| field.matches(&query));
                    }
                }
                pages.push((group, section, fields));
            }
        }
        if !pages.iter().any(|(_, section, _)| *section == self.section)
            && let Some((_, section, _)) = pages
                .iter()
                .min_by_key(|(_, section, _)| *section == Section::Bars)
        {
            self.section = *section;
        }
        let empty = pages.is_empty();
        let mut nav = div()
            .id("settings-navigation")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .px_1()
            .overflow_y_scroll()
            .track_scroll(&self.navigation_scroll)
            .when(compact_navigation, |d| d.gap_0());
        let mut last_group = None;
        let mut group_index = 0;
        let mut group_count = 0;
        let mut rows = Vec::new();
        for (index, (group, section, fields)) in pages.into_iter().enumerate() {
            if last_group != Some(group) {
                last_group = Some(group);
                group_index = index + group_count;
                group_count += 1;
                nav = nav.child(
                    div()
                        .id(group)
                        .test_support()
                        .flex_shrink_0()
                        .px_2()
                        .pb_1()
                        .when(index > 0, |d| {
                            d.pt_3().when(compact_navigation, |d| d.pt_2())
                        })
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(cx.theme().foreground)
                        .child(label(group)),
                );
            }
            let selected = section == self.section;
            if selected {
                rows = fields;
                if self.reveal_section {
                    // Search can move a row to a different position. Show its
                    // heading too when restoring the unfiltered sidebar.
                    self.navigation_scroll.scroll_to_top_of_item(group_index);
                    self.reveal_section = false;
                }
            }
            nav = nav.child(
                Button::new(section.key())
                    .flex_shrink_0()
                    .w_full()
                    .justify_start()
                    .small()
                    .when(compact_navigation, |b| b.xsmall())
                    .ghost()
                    .pl_4()
                    .icon(section.icon())
                    .when(selected, |b| b.font_weight(FontWeight::SEMIBOLD))
                    .tooltip(label(section.key()))
                    .accessibility_label(label(section.key()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_left()
                            .truncate()
                            .child(label(section.key())),
                    )
                    .selected(selected)
                    .toggled(selected)
                    .on_click(cx.listener(move |form, _, _, cx| {
                        form.plugins.clear_detail();
                        form.section = section;
                        cx.notify();
                    })),
            );
        }

        let sidebar = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .h_full()
            .w(rems(if narrow { 13. } else { 16. }))
            .bg(cx.theme().muted)
            .border_r_1()
            .border_color(cx.theme().border)
            .gap_2()
            .child(
                div().px_1().child(
                    Input::new(&self.search)
                        .id("settings-search")
                        .prefix(IconName::Search)
                        .aria_label(label("settings.search"))
                        .cleanable(true)
                        .when(compact, |i| i.small()),
                ),
            )
            .child(nav.vertical_scrollbar(&self.navigation_scroll))
            .child(
                div().px_1().child(
                    Button::new("reset-section")
                        .w_full()
                        .small()
                        .disabled(
                            empty
                                || matches!(
                                    self.section,
                                    Section::Import | Section::Plugins | Section::Associations
                                )
                                || (self.section == Section::PluginOptions
                                    && !self.plugins.can_reset()),
                        )
                        .label(label("settings.reset"))
                        .on_click(cx.listener(|form, _, win, cx| {
                            form.reset(win, cx);
                            cx.notify();
                        })),
                ),
            );

        let mut body = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_3()
            .pl_6()
            .when(narrow, |d| d.pl_3())
            .when(compact, |d| d.gap_2());
        if empty {
            body = body.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("settings.empty")),
            );
        } else {
            let heading = div()
                .flex()
                .flex_wrap()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(cx.theme().border)
                .when(!compact, |d| d.pb_2())
                .gap_2()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label(self.section.key())),
                )
                .when(self.section.scoped(), |d| {
                    d.child(
                        RadioGroup::horizontal("pref-scope")
                            .selected_index(Some(usize::from(self.current)))
                            .children(
                                ["settings.all", "settings.current"]
                                    .map(|key| Radio::new(key).label(label(key))),
                            )
                            .on_change(cx.listener(|form, index, _, cx| {
                                form.current = *index == 1;
                                cx.notify();
                            })),
                    )
                });
            let terminal_page = self.section == Section::Terminal;
            let tab_page =
                if query.is_empty() || label(self.section.key()).to_lowercase().contains(&query) {
                    self.terminal_page
                } else if label("terminal.encoding.title")
                    .to_lowercase()
                    .contains(&query)
                {
                    TerminalPage::Encodings
                } else if rows.is_empty() {
                    TerminalPage::Profiles
                } else {
                    TerminalPage::Behavior
                };
            let heading = heading.when(terminal_page, |d| {
                d.child(
                    div().flex().flex_wrap().gap_1().children(
                        [
                            ("terminal.design.title", TerminalPage::Profiles),
                            ("terminal.encoding.title", TerminalPage::Encodings),
                            ("terminal.design.behavior", TerminalPage::Behavior),
                        ]
                        .map(|(key, tab)| {
                            Button::new(key)
                                .small()
                                .ghost()
                                .selected(tab_page == tab)
                                .label(label(key))
                                .on_click(cx.listener(move |p, _, win, cx| {
                                    p.terminal_page = tab;
                                    if let Some(editor) = &p.terminal_design {
                                        editor.update(cx, |e, cx| {
                                            e.set_encodings(&p.draft.terminal_encodings, cx)
                                        });
                                    }
                                    if !p.search.read(cx).value().is_empty() {
                                        p.search
                                            .update(cx, |search, cx| search.set_value("", win, cx));
                                    }
                                    cx.notify();
                                }))
                        }),
                    ),
                )
            });
            body = body.child(heading);
            if terminal_page && tab_page == TerminalPage::Encodings {
                body = body.child(self.encodings(cx));
            } else if terminal_page && tab_page == TerminalPage::Profiles {
                body = body.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.terminal_design(win, cx)),
                );
                if self.session.is_some() {
                    body = body.child(
                        crate::controls::Checkbox::new("settings.session")
                            .label(label("settings.session"))
                            .checked(self.update_session)
                            .on_change(cx.listener(|p, v, _, cx| {
                                p.update_session = *v;
                                cx.notify();
                            })),
                    );
                }
            } else if self.section.plugin_page() {
                body = body.child(self.plugin_page(plugin_query, compact, cx));
            } else {
                let fields = div()
                    .when(self.section == Section::TextEditor, |d| {
                        d.child(self.editor_page(win, cx))
                    })
                    .when(self.section == Section::Files, |d| {
                        d.child(self.viewer_font(win, cx))
                    })
                    .flex()
                    .flex_col()
                    .gap_4()
                    .pr_3()
                    .py_1()
                    .when(compact, |d| d.gap_3())
                    .children(self.grouped_fields(rows, compact, cx))
                    .children(self.sample(win, cx));
                body = body.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .id(("pref-page", self.section as usize))
                        .child(fields),
                );
            }
        }
        div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_sm()
            .gap_3()
            .when_some(
                self.transfer_notice
                    .clone()
                    .filter(|_| self.error.is_none()),
                |d, text| {
                    d.child(
                        div()
                            .id("settings-notice")
                            .test_support()
                            .text_sm()
                            .child(text),
                    )
                },
            )
            .when_some(self.error.clone(), |d, error| {
                d.child(
                    div()
                        .id("settings-error")
                        .test_support()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            // The color sample stays selected while the sidebar has focus.
            .when_some(self.editor_controls.as_ref(), |d, controls| {
                d.track_focus(&controls.focus)
            })
            .child(div().flex().min_h_0().flex_1().child(sidebar).child(body))
    }
}

impl Workspace {
    pub(super) fn publish_settings(&mut self, next: Settings, cx: &mut Context<Self>) {
        self.apply_window_settings(next, cx);
        self.share_settings(cx);
    }

    // Settings are persisted as a single profile. Keep the other windows' copies
    // current so that their next write cannot undo a theme, language or layout edit.
    pub(super) fn share_settings(&self, cx: &mut Context<Self>) {
        for other in Self::other_workspaces(cx) {
            other.update(cx, |w, cx| {
                w.apply_window_settings(self.settings.clone(), cx);
                cx.notify();
            });
        }
    }

    fn apply_window_settings(&mut self, next: Settings, cx: &mut Context<Self>) {
        if self.settings.transfer.rate_kib != next.transfer.rate_kib {
            self.set_transfer_rate(next.transfer.rate_kib, cx);
        }
        let old = std::mem::replace(&mut self.settings, next);
        self.settings.viewers.size_units.apply();
        self.configure_viewers(cx);
        self.settings_error = None;
        for &id in self.files.keys() {
            if let Some(shell) = &self.files[&id].shell {
                shell.update(cx, |s, cx| s.configure_terminal(&self.settings, cx));
            }
            self.update_tab_settings(id, Some(&old), cx);
        }
    }

    pub(super) fn configure_viewers(&self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |ed, cx| {
                ed.configure(
                    self.settings.editor.clone(),
                    self.settings.viewers.clone(),
                    cx,
                )
            });
        }
        if let Some(preview) = &self.preview {
            preview
                .pane
                .update(cx, |pane, _| pane.configure(self.settings.viewers.clone()));
        }
    }

    pub(super) fn refresh_tab_columns(&self, id: tabs::TabId, cx: &mut Context<Self>) {
        self.update_tab_settings(id, None, cx);
    }

    fn update_tab_settings(&self, id: tabs::TabId, old: Option<&Settings>, cx: &mut Context<Self>) {
        let group = self.group(id);
        let mut columns = self.settings.columns_for(group);
        let previous = old.unwrap_or(&self.settings).columns_for(group);
        self.files[&id].pane.update(cx, |p, cx| {
            self.setup_file_content(p);
            // Keep each tab's sort and format across unrelated edits, including SSH profile overrides.
            let live = p.columns();
            for (dst, src, before) in [
                (&mut columns.local, &live.local, &previous.local),
                (&mut columns.remote, &live.remote, &previous.remote),
            ] {
                if dst.sort == before.sort {
                    dst.sort.clone_from(&src.sort);
                }
                if dst.brief == before.brief && dst.layout == before.layout {
                    dst.brief = src.brief;
                    dst.layout = src.layout;
                }
            }
            if live != &columns {
                p.set_columns(columns, cx);
            }
            let options = self.tab_options(id);
            if old.is_some_and(|prior| prior.pane_options(group).navigation != options.navigation) {
                p.set_navigation(
                    options
                        .navigation
                        .unwrap_or(self.settings.startup.navigation),
                    cx,
                );
            }
            p.set_options(options, cx);
        });
    }

    pub(super) fn preferences(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page(Section::General, window, cx);
    }

    pub(super) fn import_settings(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page(Section::Import, window, cx);
    }

    pub(crate) fn show_plugins(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page(Section::Plugins, window, cx);
    }

    pub(super) fn appearance_settings(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page(Section::General, window, cx);
    }

    pub(super) fn listing_settings(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page(Section::Listing, window, cx);
    }

    pub(crate) fn startup_settings(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page(Section::Startup, window, cx);
    }

    pub(super) fn customize(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page(Section::Bars, window, cx);
    }

    fn settings_page(&self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(label("settings.search")));
        let form = cx.new(|cx: &mut Context<Preferences>| {
            // The dialog can be closed by its footer, Escape, the close
            // affordance or another dialog. Restore only uncommitted previews.
            cx.on_release_in(window, |form, win, cx| {
                if let Some(owner) = form.owner.upgrade() {
                    let settings = &owner.read(cx).settings;
                    let (language, appearance) = (settings.language, settings.appearance);
                    if (language, appearance) != (form.draft.language, form.draft.appearance) {
                        gpui_kit::component::set_locale(language);
                        appearance.apply(win, cx);
                        cx.refresh_windows();
                    }
                }
            })
            .detach();
            cx.subscribe_in(&search, window, |form, search, event, win, cx| {
                if matches!(event, InputEvent::Change) {
                    form.plugins.reset_search();
                    form.reveal_section = true;
                    let query = search.read(cx).value().trim().to_lowercase();
                    if !query.is_empty()
                        && Section::TERMINAL_FONT_FIELDS
                            .iter()
                            .any(|key| query == label(key).to_lowercase())
                    {
                        form.section = Section::Terminal;
                        form.terminal_page = TerminalPage::Profiles;
                        form.terminal_design(win, cx)
                            .update(cx, |editor, cx| editor.show_font(win, cx));
                    }
                    cx.notify();
                }
            })
            .detach();
            let scroll_speed = cx.new(|_| {
                SliderState::new()
                    .min(f32::from(ScrollSpeed::MIN))
                    .max(f32::from(ScrollSpeed::MAX))
                    .step(1.)
                    .default_value(f32::from(self.settings.terminal_scroll_speed.percent()))
            });
            cx.subscribe(&scroll_speed, |form, _, event, cx| {
                if let SliderEvent::Change(value) = event {
                    form.draft.terminal_scroll_speed = ScrollSpeed::Percent(value.end() as u16);
                    cx.notify();
                }
            })
            .detach();
            Preferences {
                terminal_design: None,
                editor_controls: None,
                viewer_picker: None,
                terminal_page: TerminalPage::Profiles,
                scroll_speed,
                transfer_notice: None,
                pending_import: Default::default(),
                owner,
                search,
                navigation_scroll: ScrollHandle::default(),
                reveal_section: true,
                default_ssh_user: cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(self.settings.default_ssh_user.clone())
                }),
                default_ssh_key: cx.new(|cx| {
                    InputState::new(window, cx).default_value(self.settings.default_ssh_key.clone())
                }),
                icon_pattern: cx
                    .new(|cx| InputState::new(window, cx).placeholder("png, jpg, jpeg")),
                plugins: plugins::Plugins::new(window, cx),
                associations: cx.new(|cx| associations::Editor::new(window, cx)),
                draft: self.settings.clone(),
                original: serde_json::to_vec(&self.settings).ok(),
                patterns: self
                    .settings
                    .viewers
                    .formats
                    .iter()
                    .map(|rule| {
                        (
                            rule.kind.name(),
                            cx.new(|cx| {
                                InputState::new(window, cx).default_value(rule.patterns.clone())
                            }),
                        )
                    })
                    .collect(),
                profiles: settings::config_file("ssh-profiles.json")
                    .and_then(|path| remote::profile_labels(&path))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(id, profile)| (id, profile.name))
                    .collect(),
                startup_paths: self.startup_fields(window, cx),
                section,
                selected_bar: crate::menus::Bar::Bottom,
                role: Role::Cursor,
                pane: if self.files.is_empty() {
                    0
                } else {
                    self.group(self.active)
                },
                current: false,
                reset_layout: false,
                session: self.shell(),
                update_session: false,
                error: None,
            }
        });
        window.open_dialog(cx, move |dialog, win, cx| {
            let form = form.clone();
            let content = form.clone();
            crate::controls::workspace_dialog(dialog, win, cx, 84., 57.)
                .overlay_closable(false)
                .title(label("menu.settings"))
                // Each column scrolls independently. The default dialog body
                // adds another scrollbar that would move the sidebar too.
                .content(move |body, _, _| body.min_h_0().overflow_hidden().child(content.clone()))
                .footer(form.update(cx, |p, cx| p.footer(cx)))
                .on_ok(move |_, win, cx| form.update(cx, |p, cx| p.apply(win, cx)))
        });
    }
}
