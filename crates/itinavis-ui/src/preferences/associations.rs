//! Edit F3 associations without launching a helper or changing the global opt-in.
use super::*;
use crate::controls::Checkbox;
use std::{fs, io, path::Path};

// Keep disabled associations inert in older versions. Ordinary comments,
// including the examples in viewers.conf, are never interpreted as rules.
const DISABLED: &str = "# itinavis-disabled: ";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Program,
    Text,
    Blocks,
    Syntax,
}

impl Kind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Program => "",
            Self::Text => "itinavis-viewer-v1|",
            Self::Blocks => "itinavis-viewer-v2|",
            Self::Syntax => "itinavis-viewer-v3|",
        }
    }
}

#[derive(Default, PartialEq, Eq)]
struct Rule {
    enabled: bool,
    kind: Kind,
    extensions: String,
    program: String,
}

impl Rule {
    fn parse(line: &str) -> Option<Self> {
        let line = line.trim();
        let (enabled, line) = if let Some(rule) = line.strip_prefix(DISABLED) {
            (false, rule)
        } else if line.is_empty() || line.starts_with('#') {
            return None;
        } else {
            (true, line)
        };
        // Show malformed entries for repair instead of silently dropping them.
        let (extensions, viewer) = line.split_once('=').unwrap_or((line, ""));
        let viewer = viewer.trim();
        let kind = [Kind::Text, Kind::Blocks, Kind::Syntax]
            .into_iter()
            .find(|kind| viewer.starts_with(kind.prefix()))
            .unwrap_or_default();
        Some(Self {
            enabled,
            kind,
            extensions: extensions.trim().into(),
            program: viewer[kind.prefix().len()..].into(),
        })
    }

    fn line(&self) -> String {
        format!("{}={}{}", self.extensions, self.kind.prefix(), self.program)
    }

    fn validate(&self) -> Result<(), &'static str> {
        let mut extensions = self.extensions.split(',').map(str::trim);
        if self.extensions.contains(['\r', '\n'])
            || extensions.clone().any(|ext| {
                ext.is_empty()
                    || !ext
                        .chars()
                        .all(|c| c.is_alphanumeric() || "+_-".contains(c))
            })
        {
            return Err("associations.bad_extensions");
        }
        let program = Path::new(&self.program);
        if program.file_name().is_none()
            || self.program.contains(char::is_control)
            || self.program.trim() != self.program
            || (cfg!(windows) && self.program.contains(['"', '|', '?', '*', '<', '>']))
        {
            return Err("associations.bad_path");
        }
        // Reuse the dispatcher's platform and SDK checks, even for a rule
        // shadowed by a previous one. resolve never opens the executable.
        let sample = format!("sample.{}", extensions.next().unwrap());
        if !matches!(
            ViewerPlugin::resolve(Path::new(&sample), &self.line()),
            Ok(Some(viewer)) if viewer.is_preview() == (self.kind != Kind::Program)
        ) {
            return Err("associations.bad_path");
        }
        Ok(())
    }
}

fn encode(original: &str, rules: &[Rule]) -> String {
    let text = original.trim_start_matches('\u{feff}');
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut result = original[..original.len() - text.len()].to_owned();
    let mut remaining = rules.iter();
    let append = |result: &mut String, rule: &Rule| {
        if !rule.enabled {
            result.push_str(DISABLED);
        }
        result.push_str(&rule.line());
    };
    for raw in text.split_inclusive('\n') {
        if let Some(previous) = Rule::parse(raw) {
            let Some(rule) = remaining.next() else {
                continue;
            };
            if &previous != rule {
                append(&mut result, rule);
                result.push_str(&raw[raw.trim_end_matches(['\r', '\n']).len()..]);
                continue;
            }
        }
        result.push_str(raw);
    }
    for rule in remaining {
        if !result.trim_start_matches('\u{feff}').is_empty() && !result.ends_with('\n') {
            result.push_str(newline);
        }
        append(&mut result, rule);
        result.push_str(newline);
    }
    result
}

#[derive(Debug)]
struct AssociationLock(fs::File);

impl Drop for AssociationLock {
    fn drop(&mut self) {
        // Closing the file alone can leave a lock held by a child process
        // between fork and exec. Release it when the transaction ends.
        let _ = self.0.unlock();
    }
}

/// Keep the lock until the other settings have committed. Rollback must
/// not overwrite a newer file from an editor that ignores our lock.
#[derive(Debug)]
pub(super) struct Pending {
    _lock: AssociationLock,
    before: Config,
    updated: String,
}

impl Pending {
    pub(super) fn restore(self) -> io::Result<()> {
        let path = self.before.path;
        if fs::read_to_string(&path)? != self.updated {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        match self.before.previous {
            Some(original) => itinavis_config::write_config(&path, original.as_bytes()),
            None => fs::remove_file(path),
        }
    }
}

#[derive(Clone, Debug)]
struct Config {
    path: PathBuf,
    previous: Option<String>,
}

impl Config {
    fn read(path: PathBuf) -> io::Result<Self> {
        let previous = match fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(Self { path, previous })
    }

    fn text(&self) -> &str {
        self.previous.as_deref().unwrap_or_default()
    }

    fn save(&self, rules: &[Rule]) -> io::Result<Option<Pending>> {
        let updated = encode(self.text(), rules);
        if updated == self.text() {
            return Ok(None);
        }
        fs::create_dir_all(self.path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        // The lock must survive the atomic replacement of the actual file.
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.path.with_extension("conf.lock"))?;
        lock.try_lock()?;
        let lock = AssociationLock(lock);
        if Self::read(self.path.clone())?.previous != self.previous {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        itinavis_config::write_config(&self.path, updated.as_bytes())?;
        Ok(Some(Pending {
            _lock: lock,
            before: self.clone(),
            updated,
        }))
    }
}

struct Row {
    enabled: bool,
    kind: Kind,
    extensions: Entity<InputState>,
    program: Entity<InputState>,
}

impl Row {
    fn new(rule: Rule, win: &mut Window, cx: &mut App) -> Self {
        let mut field = |value: String, hint: String| {
            cx.new(|cx| {
                InputState::new(win, cx)
                    .placeholder(hint)
                    .default_value(value)
            })
        };
        Self {
            enabled: rule.enabled,
            kind: rule.kind,
            extensions: field(rule.extensions, "txt,log".into()),
            program: field(rule.program, label("terminal.local.program_path")),
        }
    }

    fn value(&self, cx: &App) -> Rule {
        Rule {
            enabled: self.enabled,
            kind: self.kind,
            extensions: self.extensions.read(cx).value().trim().into(),
            program: self.program.read(cx).value().to_string(),
        }
    }
}

#[derive(Default)]
pub(super) struct Editor {
    config: Option<Config>,
    rows: Vec<Row>,
    error: Option<String>,
}

impl Editor {
    pub(super) fn new(win: &mut Window, cx: &mut Context<Self>) -> Self {
        let path = settings::config_file("viewers.conf");
        let job = cx.background_spawn(async move { Config::read(path?) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |editor, win, cx| {
                match result {
                    Ok(config) => {
                        editor.rows = config
                            .text()
                            .trim_start_matches('\u{feff}')
                            .lines()
                            .filter_map(Rule::parse)
                            .map(|r| Row::new(r, win, cx))
                            .collect();
                        editor.config = Some(config);
                    }
                    Err(error) => {
                        editor.error = Some(format!("{} · {error}", label("associations.failed")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Self::default()
    }

    pub(super) fn prepare(&self, win: &mut Window, cx: &App) -> Result<Option<Pending>, String> {
        let Some(config) = &self.config else {
            return Ok(None);
        };
        let rules: Vec<_> = self.rows.iter().map(|row| row.value(cx)).collect();
        // An existing malformed association should be available for repair
        // without blocking unrelated settings or rewriting viewers.conf.
        if encode(config.text(), &rules) == config.text() {
            return Ok(None);
        }
        for (i, rule) in rules.iter().enumerate() {
            if let Err(key) = rule.validate() {
                let row = &self.rows[i];
                let input = if key == "associations.bad_extensions" {
                    row.extensions.clone()
                } else {
                    row.program.clone()
                };
                win.on_next_frame(move |win, cx| input.update(cx, |f, cx| f.focus(win, cx)));
                return Err(format!(
                    "{} · {} · {}",
                    label("associations.editor"),
                    i + 1,
                    label(key)
                ));
            }
        }
        config.save(&rules).map_err(|error| {
            if error.kind() == io::ErrorKind::ResourceBusy {
                label("associations.changed")
            } else {
                format!("{} · {error}", label("associations.failed"))
            }
        })
    }

    pub(super) fn accept(&mut self, pending: Pending) {
        if let Some(config) = &mut self.config {
            config.previous = Some(pending.updated);
        }
        self.error = None;
    }

    fn browse(&self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        let input = self.rows[i].program.clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("associations.pick").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.first() else { return };
            let _ = owner.update_in(cx, |editor, win, cx| {
                if let Some(value) = path.to_str() {
                    input.update(cx, |field, cx| field.set_value(value.to_owned(), win, cx));
                } else {
                    editor.error = Some(label("associations.bad_path"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn row(&self, i: usize, cx: &Context<Self>) -> Div {
        let row = &self.rows[i];
        let kinds = [
            ("associations.program", Kind::Program),
            ("associations.text", Kind::Text),
            ("associations.blocks", Kind::Blocks),
            ("associations.syntax", Kind::Syntax),
        ];
        let icon = |key: &'static str, image| {
            Button::new((key, i))
                .small()
                .ghost()
                .icon(image)
                .tooltip(label(key))
                .accessibility_label(label(key))
        };
        let field = |key: &'static str, state: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .text_xs()
                .child(label(key))
                .child(
                    Input::new(state)
                        .id((key, i))
                        .small()
                        .aria_label(label(key)),
                )
        };
        let controls = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(format!("{}.", i + 1))
            .child(
                Checkbox::new(("associations.active", i))
                    .checked(row.enabled)
                    .label(label("associations.active"))
                    .on_change(cx.listener(move |editor, enabled, _, cx| {
                        editor.rows[i].enabled = *enabled;
                        cx.notify();
                    })),
            )
            .children(kinds.map(|(key, kind)| {
                Button::new((key, i))
                    .small()
                    .label(label(key))
                    .selected(row.kind == kind)
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.rows[i].kind = kind;
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .children(
                [
                    ("toolbar.earlier", IconName::ArrowUp, -1),
                    ("toolbar.later", IconName::ArrowDown, 1),
                ]
                .map(|(key, image, by)| {
                    let target = i.checked_add_signed(by).filter(|n| *n < self.rows.len());
                    icon(key, image)
                        .disabled(target.is_none())
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            if let Some(other) = target {
                                editor.rows.swap(i, other);
                                editor.error = None;
                                cx.notify();
                            }
                        }))
                }),
            )
            .child(
                icon("associations.remove", IconName::Close).on_click(cx.listener(
                    move |editor, _, _, cx| {
                        editor.rows.remove(i);
                        editor.error = None;
                        cx.notify();
                    },
                )),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_shrink_0()
            .p_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(controls)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_end()
                    .child(field("associations.extensions", &row.extensions).w(rems(10.)))
                    .child(field("terminal.local.program_path", &row.program).flex_1())
                    .child(icon("associations.pick", IconName::Folder).on_click(
                        cx.listener(move |editor, _, win, cx| editor.browse(i, win, cx)),
                    )),
            )
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("associations.hint")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children((0..self.rows.len()).map(|i| self.row(i, cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Button::new("associations.add")
                            .small()
                            .label(label("associations.add"))
                            .disabled(self.config.is_none())
                            .on_click(cx.listener(|editor, _, win, cx| {
                                let row = Row::new(Rule::default(), win, cx);
                                let input = row.extensions.clone();
                                editor.rows.push(row);
                                win.on_next_frame(move |win, cx| {
                                    input.update(cx, |f, cx| f.focus(win, cx))
                                });
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("associations.save_hint")),
                    ),
            )
            .when(self.config.is_none() && self.error.is_none(), |d| {
                d.child(label("status.working"))
            })
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_color(cx.theme().danger).child(error))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, Kind, Rule, ViewerPlugin, encode};
    use std::{fs, io, path::Path};

    fn example() -> Rule {
        Rule {
            enabled: false,
            kind: Kind::Program,
            extensions: "txt, LOG".into(),
            program: std::env::temp_dir()
                .join("Test = Viewer.exe")
                .display()
                .to_string(),
        }
    }

    #[test]
    fn portable_sdk_paths_round_trip_without_enabling_relative_programs() {
        let text = "md,markdown=itinavis-viewer-v1|plugins/itinavis-outline";
        let mut rule = Rule::parse(text).unwrap();
        rule.validate().unwrap();
        assert_eq!(rule.line(), text);
        rule.kind = Kind::Program;
        assert_eq!(rule.validate(), Err("associations.bad_path"));
        rule.kind = Kind::Text;
        rule.program = "plugins/../viewer.exe".into();
        assert_eq!(rule.validate(), Err("associations.bad_path"));
    }

    #[test]
    fn comments_examples_and_unmodified_lines_round_trip_without_formatting_changes() {
        let input = "\u{feff}  # txt=example.exe\r\n\r\n txt, LOG = /opt/x=y \r\n# Keep me";
        let rule = Rule::parse("txt, LOG=/opt/x=y").unwrap();
        assert_eq!(encode(input, &[rule]), input);
        assert_eq!(
            encode(input, &[]),
            "\u{feff}  # txt=example.exe\r\n\r\n# Keep me"
        );
        let added = encode("# Notes\r\n# End", &[example()]);
        assert!(added.starts_with("# Notes\r\n# End\r\n# itinavis-disabled: txt, LOG="));
        assert!(added.ends_with("\r\n"));
        assert!(Rule::parse("# md=itinavis-viewer-v1|/opt/viewer").is_none());
    }

    #[test]
    fn disabled_rules_are_inert_and_the_first_enabled_match_wins() {
        let path = Path::new("example.log");
        let mut rows = vec![example()];
        let disabled = encode("", &rows);
        assert!(ViewerPlugin::resolve(path, &disabled).unwrap().is_none());
        assert!(Rule::parse(&disabled).unwrap() == rows[0]);
        rows[0].enabled = true;
        rows.push(Rule {
            enabled: true,
            kind: Kind::Blocks,
            ..example()
        });
        for kind in [Kind::Text, Kind::Blocks, Kind::Syntax] {
            rows[1].kind = kind;
            rows[1].validate().unwrap();
            let rules = encode(&disabled, &rows);
            assert!(
                !ViewerPlugin::resolve(path, &rules)
                    .unwrap()
                    .unwrap()
                    .is_preview()
            );
            rows.swap(0, 1);
            let changed = encode(&rules, &rows);
            assert!(
                ViewerPlugin::resolve(path, &changed)
                    .unwrap()
                    .unwrap()
                    .is_preview()
            );
            assert!(Rule::parse(changed.lines().next().unwrap()).unwrap() == rows[0]);
            rows.swap(0, 1);
        }
    }

    #[test]
    fn malformed_extensions_programs_and_control_characters_cannot_add_a_second_rule() {
        for value in [
            "",
            "*.txt",
            "md,,txt",
            "md, .toml",
            "md\nlog",
            "#foo",
            "a=b",
        ] {
            let rule = Rule {
                extensions: value.into(),
                ..example()
            };
            assert_eq!(rule.validate(), Err("associations.bad_extensions"));
        }
        let mut rule = example();
        rule.validate().unwrap();
        rule.program.push_str("\r\nx=program.exe");
        assert_eq!(rule.validate(), Err("associations.bad_path"));
        rule.program = "relative.exe".into();
        assert_eq!(rule.validate(), Err("associations.bad_path"));
        rule.program = std::env::temp_dir()
            .join("view.wlx64")
            .display()
            .to_string();
        rule.kind = Kind::Text;
        assert_eq!(rule.validate(), Err("associations.bad_path"));
    }

    #[test]
    fn save_preserves_a_newer_file_and_distinguishes_empty_from_missing() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("viewers.conf");
        let first = Config::read(path.clone()).unwrap();
        first.clone().save(&[]).unwrap();
        assert!(!path.exists());
        fs::write(&path, "").unwrap();
        assert_eq!(
            first.save(&[example()]).unwrap_err().kind(),
            io::ErrorKind::ResourceBusy
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        let next = Config::read(path.clone()).unwrap();
        next.save(&[example()]).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .starts_with("# itinavis-disabled: ")
        );
        let stale = Config::read(path.clone()).unwrap();
        fs::write(&path, "# External edit").unwrap();
        assert_eq!(
            stale.save(&[]).unwrap_err().kind(),
            io::ErrorKind::ResourceBusy
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "# External edit");
    }

    #[test]
    fn rollback_releases_the_lock_even_with_a_duplicate_handle() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("viewers.conf");
        let config = Config::read(path).unwrap();
        let pending = config.save(&[example()]).unwrap().unwrap();
        // Simulate a child retaining a copy of the file until exec.
        let duplicate = pending._lock.0.try_clone().unwrap();
        assert_eq!(
            config.save(&[example()]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        pending.restore().unwrap();
        config.save(&[example()]).unwrap().unwrap();
        drop(duplicate);
    }

    #[test]
    fn failed_apply_restores_the_original_file_unless_another_editor_changed_it() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("viewers.conf");
        for previous in [None, Some("# Existing\r\n")] {
            if let Some(text) = previous {
                fs::write(&path, text).unwrap();
            }
            let config = Config::read(path.clone()).unwrap();
            let pending = config.save(&[example()]).unwrap().unwrap();
            pending.restore().unwrap();
            assert_eq!(
                Config::read(path.clone()).unwrap().previous.as_deref(),
                previous
            );
        }
        let config = Config::read(path.clone()).unwrap();
        let pending = config.save(&[example()]).unwrap().unwrap();
        fs::write(&path, "# Newer file").unwrap();
        assert_eq!(
            pending.restore().unwrap_err().kind(),
            io::ErrorKind::ResourceBusy
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "# Newer file");
    }

    #[gpui_kit::test]
    async fn association_page_shares_apply_and_cancel_with_preferences(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::{Workspace, bind_keys, settings};
        use gpui_kit::{AppContext, px, size, test::TestWindowExt};
        use itinavis_files::{LocalFiles, Location};
        use std::{sync::Arc, time::Duration};

        let file = settings::config_file("viewers.conf").unwrap();
        let initial = format!("# User note\n{}\n", example().line());
        fs::write(&file, &initial).unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: file.parent().unwrap().to_owned(),
        };
        let (window, _) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(1080.), px(760.)));
        let step = |cx: &mut gpui_kit::TestAppContext, key: &'static str| {
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                match key {
                    "open" => win.press("ctrl-,", cx),
                    "associations.editor" | "cancel" | "ok" | "apply" | "associations.add" => {
                        win.click(key, cx)
                    }
                    other => win.click((other, 0usize), cx),
                }
            })
            .unwrap();
            cx.background_executor
                .advance_clock(Duration::from_millis(300));
            cx.run_until_parked();
        };
        for key in [
            "open",
            "associations.editor",
            "associations.remove",
            "associations.add",
            "cancel",
        ] {
            step(cx, key);
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), initial);
        for key in [
            "open",
            "associations.editor",
            "associations.blocks",
            "associations.active",
            "apply",
        ] {
            step(cx, key);
        }
        let saved = fs::read_to_string(&file).unwrap();
        step(cx, "associations.remove");
        step(cx, "cancel");
        assert_eq!(fs::read_to_string(&file).unwrap(), saved);
        assert!(
            saved.starts_with("# User note\n# itinavis-disabled: txt, LOG=itinavis-viewer-v2|"),
            "{saved}"
        );
        assert!(
            ViewerPlugin::resolve(Path::new("x.txt"), &saved)
                .unwrap()
                .is_none()
        );
    }
}
