use super::masks::Masks;
use super::*;
use chrono::{DateTime, Local, Months, NaiveDate, NaiveDateTime, TimeDelta, TimeZone};
use serde::{Deserialize, Serialize};
use std::time::SystemTime;

// Save criteria by field name so newly added inputs can have a default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Criteria {
    pub fields: std::collections::BTreeMap<String, String>,
    pub rules: Rules,
    pub plugins: plugins::Spec,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Attr {
    #[default]
    Any,
    Required,
    Excluded,
}

impl Attr {
    fn accepts(self, value: Option<bool>) -> bool {
        self == Self::Any || Some(self == Self::Required) == value
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Rules {
    pub current_only: bool,
    pub case: bool,
    // Presets written before this switch used whole-name wildcard masks.
    #[serde(default)]
    pub partial: bool,
    pub name_regex: bool,
    pub selected: bool,
    pub archives: bool,
    pub documents: bool,
    pub all_entries: bool,
    pub text_regex: bool,
    pub whole_word: bool,
    pub hex: bool,
    pub negative: bool,
    pub escapes: bool,
    pub encoding: Encoding,
    pub unit: Units,
    pub age_unit: Age,
    pub older_unit: Age,
    pub comparison: SizeComparison,
    pub without_text: bool,
    pub kind: ObjectKind,
    pub hidden: Attr,
    pub system: Attr,
    pub readonly: Attr,
    pub archive_bit: Attr,
    pub compressed: Attr,
    pub encrypted: Attr,
    pub dup_name: bool,
    pub dup_size: bool,
    pub dup_content: bool,
    pub dup_time: bool,
    pub dup_plugin: bool,
    pub ignore_extension: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            partial: true,
            current_only: false,
            case: false,
            name_regex: false,
            selected: false,
            archives: false,
            documents: false,
            all_entries: false,
            text_regex: false,
            whole_word: false,
            hex: false,
            negative: false,
            escapes: false,
            encoding: Encoding::default(),
            unit: Units::default(),
            age_unit: Age::default(),
            older_unit: Age::default(),
            comparison: SizeComparison::default(),
            without_text: false,
            kind: ObjectKind::default(),
            hidden: Attr::Any,
            system: Attr::Any,
            readonly: Attr::Any,
            archive_bit: Attr::Any,
            compressed: Attr::Any,
            encrypted: Attr::Any,
            dup_name: false,
            dup_size: false,
            dup_content: false,
            dup_time: false,
            dup_plugin: false,
            ignore_extension: false,
        }
    }
}

impl Rules {
    pub fn duplicates(&self) -> bool {
        self.dup_name || self.dup_size || self.dup_content || self.dup_time || self.dup_plugin
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Encoding {
    #[default]
    Auto,
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1251,
    Dos866,
    Windows1252,
    Koi8R,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Units {
    #[default]
    Bytes,
    KiB,
    MiB,
    GiB,
    TiB,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Age {
    Minutes,
    Hours,
    #[default]
    Days,
    Weeks,
    Months,
    Years,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum ObjectKind {
    #[default]
    Any,
    Files,
    Folders,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum SizeComparison {
    #[default]
    Range,
    Equal,
    Greater,
    AtLeast,
    Less,
    AtMost,
}

impl SizeComparison {
    fn limits(
        self,
        value: &str,
        end: &str,
        unit: Units,
    ) -> Result<(Option<u64>, Option<u64>), &'static str> {
        let n = size(value, unit)?;
        if self == Self::Range {
            return Ok((n, size(end, unit)?));
        }
        let n = n.ok_or("search.error.numbers")?;
        Ok(match self {
            Self::Equal => (Some(n), Some(n)),
            Self::Greater => (Some(n.checked_add(1).ok_or("search.error.numbers")?), None),
            Self::AtLeast => (Some(n), None),
            Self::Less => (None, Some(n.checked_sub(1).ok_or("search.error.numbers")?)),
            Self::AtMost => (None, Some(n)),
            Self::Range => unreachable!(),
        })
    }
}

pub(super) struct Query {
    masks: Masks,
    pub plugins: plugins::Filter,
    #[cfg(windows)]
    pub index: Option<index::Executable>,
    pub text: Option<Content>,
    pub rules: Rules,
    pub roots: Vec<String>,
    pub selection: HashSet<PathBuf>,
    pub depth: usize,
    pub archives: bool,
    min: Option<u64>,
    max: Option<u64>,
    from: Option<SystemTime>,
    until: Option<SystemTime>,
}

fn size(text: &str, unit: Units) -> Result<Option<u64>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let factor = match unit {
        Units::Bytes => 1,
        Units::KiB => 1 << 10,
        Units::MiB => 1 << 20,
        Units::GiB => 1 << 30,
        Units::TiB => 1 << 40,
    };
    text.parse::<u64>()
        .ok()
        .and_then(|v| v.checked_mul(factor))
        .map(Some)
        .ok_or("search.error.numbers")
}

fn date(text: &str, end: bool) -> Result<Option<SystemTime>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let day = ["%Y-%m-%d", "%d.%m.%Y"]
        .iter()
        .find_map(|fmt| NaiveDate::parse_from_str(text, fmt).ok());
    let bound = if let Some(day) = day {
        if end {
            day.and_hms_nano_opt(23, 59, 59, 999_999_999)
        } else {
            day.and_hms_opt(0, 0, 0)
        }
    } else {
        [
            "%Y-%m-%d %H:%M:%S",
            "%d.%m.%Y %H:%M:%S",
            "%Y-%m-%d %H:%M",
            "%d.%m.%Y %H:%M",
        ]
        .iter()
        .find_map(|fmt| NaiveDateTime::parse_from_str(text, fmt).ok())
        .and_then(|value| {
            let seconds = if text.matches(':').count() == 1 {
                60
            } else {
                1
            };
            if end {
                value.checked_add_signed(TimeDelta::seconds(seconds) - TimeDelta::nanoseconds(1))
            } else {
                Some(value)
            }
        })
    }
    .ok_or("search.error.bad_date")?;
    let local = Local.from_local_datetime(&bound);
    let result = if end {
        local.latest()
    } else {
        local.earliest()
    }
    .ok_or("search.error.bad_date")?;
    // SystemTime on Windows cannot represent pre-1601 dates.
    if result.timestamp() < -11_644_473_600 {
        return Err("search.error.bad_date");
    }
    Ok(Some(result.into()))
}

fn recent(now: DateTime<Local>, age: u32, unit: Age) -> Option<SystemTime> {
    let n = i64::from(age);
    let when = match unit {
        Age::Minutes => now.checked_sub_signed(TimeDelta::try_minutes(n)?),
        Age::Hours => now.checked_sub_signed(TimeDelta::try_hours(n)?),
        Age::Days => now.checked_sub_signed(TimeDelta::try_days(n)?),
        Age::Weeks => now.checked_sub_signed(TimeDelta::try_weeks(n)?),
        Age::Months => now.checked_sub_months(Months::new(age)),
        Age::Years => now.checked_sub_months(Months::new(age.checked_mul(12)?)),
    }?;
    (when.timestamp() >= -11_644_473_600).then(|| when.into())
}

impl Query {
    #[cfg(test)]
    pub(super) fn new(
        fields: [&str; 4],
        recursive: bool,
        case: bool,
    ) -> Result<Self, &'static str> {
        let mut values = [""; FIELDS.len()];
        values[..4].copy_from_slice(&fields);
        Self::compile(
            values,
            Rules {
                case,
                current_only: !recursive,
                ..Default::default()
            },
            HashSet::new(),
        )
    }

    pub(super) fn compile(
        values: [&str; FIELDS.len()],
        rules: Rules,
        selection: HashSet<PathBuf>,
    ) -> Result<Self, &'static str> {
        if values.iter().any(|s| s.len() > 4096) {
            return Err("search.error.too_long");
        }
        let [
            pattern,
            content,
            min,
            max,
            roots,
            depth,
            exclude,
            from,
            until,
            age,
            older,
        ] = values;
        let content = if rules.without_text { "" } else { content };
        let (min, max) = rules.comparison.limits(min, max, rules.unit)?;
        if min.zip(max).is_some_and(|(lo, hi)| lo > hi) {
            return Err("search.error.numbers");
        }
        let mut from = date(from, false)?;
        let mut until = date(until, true)?;
        let now = Local::now();
        if !age.trim().is_empty() {
            let age = age
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("search.error.bad_date")?;
            let start = recent(now, age, rules.age_unit).ok_or("search.error.bad_date")?;
            from = Some(from.map_or(start, |date| date.max(start)));
            until = Some(until.map_or(now.into(), |date| date.min(now.into())));
        }
        if !older.trim().is_empty() {
            let end = older
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0)
                .and_then(|n| recent(now, n, rules.older_unit))
                .and_then(|end| end.checked_sub(Duration::from_nanos(100)))
                .ok_or("search.error.bad_date")?;
            until = Some(until.map_or(end, |date| date.min(end)));
        }
        if from.zip(until).is_some_and(|(lo, hi)| lo > hi) {
            return Err("search.error.bad_date");
        }
        if rules.selected && selection.is_empty() {
            return Err("search.error.empty_selection");
        }
        let archives = rules.archives || (rules.documents && !content.is_empty());
        if archives && rules.duplicates() {
            return Err("search.error.duplicate_archive");
        }
        if rules.kind == ObjectKind::Folders
            && (!content.is_empty() || rules.duplicates() || min.is_some() || max.is_some())
        {
            return Err("search.error.folders_only");
        }
        let depth = if rules.current_only {
            0
        } else if depth.trim().is_empty() {
            usize::MAX
        } else {
            depth.trim().parse().map_err(|_| "search.error.bad_depth")?
        };
        let roots = if rules.selected {
            vec![]
        } else {
            roots
                .split(';')
                .map(|s| s.trim().trim_matches('"'))
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        Ok(Self {
            plugins: plugins::Filter::default(),
            masks: Masks::compile(
                pattern,
                exclude,
                rules.name_regex,
                rules.case,
                rules.partial,
            )?,
            #[cfg(windows)]
            index: None,
            text: if rules.without_text {
                None
            } else {
                Content::compile(content, rules)?
            },
            rules,
            roots,
            selection,
            depth,
            archives,
            min,
            max,
            from,
            until,
        })
    }

    #[cfg(test)]
    pub(super) fn accepts(&self, item: &Entry) -> bool {
        self.accepts_at(item, &item.path)
    }

    pub(super) fn accepts_at(&self, item: &Entry, relative: &Path) -> bool {
        let r = self.rules;
        let meta = item.metadata;
        let attr = |mask| meta.attributes.map(|bits| bits & mask != 0);
        let readonly = attr(1).or_else(|| meta.permissions.map(|mode| mode & 0o222 == 0));
        match item.kind {
            Kind::Other => return false,
            Kind::Folder
                if r.kind == ObjectKind::Files || self.text.is_some() || r.duplicates() =>
            {
                return false;
            }
            Kind::File if r.kind == ObjectKind::Folders => return false,
            _ => {}
        }
        self.min.is_none_or(|m| item.size.is_some_and(|v| v >= m))
            && self.max.is_none_or(|m| item.size.is_some_and(|v| v <= m))
            && self
                .from
                .is_none_or(|d| meta.modified.is_some_and(|v| v >= d))
            && self
                .until
                .is_none_or(|d| meta.modified.is_some_and(|v| v <= d))
            && r.hidden.accepts(Some(item.hidden))
            && r.system.accepts(Some(item.system))
            && r.readonly.accepts(readonly)
            && r.archive_bit.accepts(attr(0x20))
            && r.compressed.accepts(attr(0x800))
            && r.encrypted.accepts(attr(0x4000))
            && self.masks.matches(relative)
            && self.plugins.accepts(item)
    }

    pub(super) fn descend(&self, relative: &Path) -> bool {
        self.masks.descend(relative)
    }

    pub(super) fn open_archive(&self, path: &Path) -> bool {
        self.archives
            && if self.rules.archives {
                archives::supported(path)
            } else {
                archives::document(path)
            }
    }

    #[cfg(windows)]
    pub(super) fn index_candidate(&self, relative: &Path) -> bool {
        self.masks.matches(relative) || self.open_archive(relative)
    }

    pub(super) fn visible(&self, item: &Entry, mut options: PaneOptions) -> bool {
        if self.rules.all_entries || self.rules.hidden == Attr::Required {
            options.show_hidden = true;
            options.show_dots = true;
        }
        if self.rules.all_entries || self.rules.system == Attr::Required {
            options.show_system = true;
        }
        filter::visible(item, options)
    }
}

impl Search {
    pub(super) fn query(&self, _root: &Location, cx: &App) -> Result<Query, &'static str> {
        let mut selection = HashSet::new();
        if self.rules.selected {
            let pane = self.pane.upgrade().ok_or("usage.map.changed")?;
            let p = pane.read(cx);
            if p.folder.path != self.root.path || !self.root.matches(&p.folder) {
                return Err("usage.map.changed");
            }
            selection.extend(p.selected_items().into_iter().map(|item| item.path));
        }
        let mut query = Query::compile(
            self.values(cx).each_ref().map(|s| s.as_str()),
            self.rules,
            selection,
        )?;
        let local = !_root.source.is_remote() && _root.source.local_staging() && !query.archives;
        query.plugins = self
            .plugins
            .snapshot(cx)
            .compile(local, self.rules.dup_plugin)?;
        #[cfg(windows)]
        let query = self.index.attach(query, _root)?;
        Ok(query)
    }

    pub(super) fn criteria_snapshot(&self, cx: &App) -> Criteria {
        Criteria {
            fields: FIELDS
                .iter()
                .zip(self.values(cx))
                .map(|((id, _), value)| (id.to_string(), value.to_string()))
                .collect(),
            rules: self.rules,
            plugins: self.plugins.snapshot(cx),
        }
    }

    pub(super) fn apply_criteria(
        &mut self,
        data: Criteria,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset(cx);
        #[cfg(windows)]
        {
            self.index = Default::default();
        }
        self.rules = data.rules;
        self.collapsed = false;
        self.help_open = false;
        #[cfg(windows)]
        {
            self.index_open = false;
        }
        self.plugins = plugins::Editor::new(data.plugins, win, cx);
        self.section = form::Section::default();
        for ((key, _), field) in FIELDS.iter().zip(&self.fields) {
            let text = data.fields.get(*key).cloned().unwrap_or_default();
            field.update(cx, |f, cx| f.set_value(text, win, cx));
        }
        self.fields[0].update(cx, |field, cx| field.focus(win, cx));
        cx.notify();
    }
}
