use super::*;
use itinavis_files_ui::{ColumnSet, ColumnSettings, FileColors, SortKey};
use itinavis_import::{Change, Profile};
use std::collections::{BTreeSet, HashSet};

pub(super) struct Preview {
    pub draft: Settings,
    pub changes: Vec<String>,
    pub skipped: Vec<String>,
}

fn color_field<'a>(colors: &'a mut FileColors, field: &str) -> &'a mut Option<u32> {
    match field {
        "base_text" => &mut colors.foreground,
        "base_bg" => &mut colors.background,
        "marked_row" => &mut colors.marked,
        "cursor_row" => &mut colors.cursor,
        "base_cursor_text" => &mut colors.cursor_text,
        _ => unreachable!(),
    }
}
fn flag<'a>(o: &'a mut itinavis_files_ui::PaneOptions, name: &str) -> &'a mut bool {
    match name {
        "parent_at_root" => &mut o.parent_at_root,
        "always_root" => &mut o.always_root,
        "show_hidden" => &mut o.show_hidden,
        "show_system" => &mut o.show_system,
        "dim_hidden" => &mut o.selection.dim_hidden,
        "hidden_badge" => &mut o.hidden_overlay,
        "brackets" => &mut o.brackets,
        "suffix_dir" => &mut o.trailing_separator,
        "pref_drive_bar" => &mut o.drive_bar,
        "pref_drive_selector" => &mut o.drive_selector,
        "show_path_bar" => &mut o.show_path,
        "crumb_bar" => &mut o.breadcrumbs,
        "show_columns" => &mut o.column_header,
        "show_status" => &mut o.status_bar,
        _ => unreachable!(),
    }
}
fn colors(settings: &mut ColumnSettings, dark: bool) -> &mut FileColors {
    if dark {
        &mut settings.dark
    } else {
        &mut settings.light
    }
}
fn change_flag(
    s: &mut Settings,
    name: &str,
    value: bool,
    dark: bool,
    groups: [PaneId; 2],
) -> (String, String) {
    let describe = |b| label(if b { "import_on" } else { "import_off" });
    let flag_slot = match name {
        "top_bar" => Some(&mut s.bars.top),
        "side_bar" => Some(&mut s.bars.vertical),
        "pref_show_tabs" => Some(&mut s.show_tabs),
        "command" => Some(&mut s.command),
        "buttons" => Some(&mut s.buttons),
        _ => None,
    };
    let before = if let Some(field) = flag_slot {
        describe(std::mem::replace(field, value))
    } else if matches!(name, "solid_cursor" | "solid_mark") {
        let field = |c: &mut ColumnSettings| {
            let c = colors(c, dark);
            if name == "solid_cursor" {
                c.inverse_cursor
            } else {
                c.inverse_selection
            }
        };
        let before = field(&mut s.columns);
        s.edit_columns(None, |c| {
            let c = colors(c, dark);
            if name == "solid_cursor" {
                c.inverse_cursor = value;
            } else {
                c.inverse_selection = value;
            }
        });
        describe(before)
    } else if name == "both_drive_bars" {
        let old = s.pane_options(groups[1]).drive_bar;
        s.edit_panes(Some(groups[1]), |o| o.drive_bar = value);
        describe(old)
    } else {
        let old = groups.map(|id| describe(*flag(&mut s.pane_options(id), name)));
        s.edit_panes(None, |o| *flag(o, name) = value);
        if old[0] == old[1] {
            old[0].clone()
        } else {
            old.join(" / ")
        }
    };
    (before, describe(value))
}

fn show_color(color: Option<u32>) -> String {
    color
        .map(|n| format!("#{n:06X}"))
        .unwrap_or_else(|| label("import_default"))
}
fn title(key: &str) -> String {
    match key {
        "name" | "size" => label(key),
        "extension" | "modified" | "attributes" | "permissions" | "owner" | "group" => {
            label(&format!("field_{key}"))
        }
        _ => key.to_owned(),
    }
}
fn widths(set: &ColumnSet) -> String {
    set.fields
        .iter()
        .filter(|c| c.visible)
        .map(|c| format!("{} {}", title(&c.id), c.width))
        .collect::<Vec<_>>()
        .join(", ")
}
fn order(keys: &[SortKey]) -> String {
    keys.iter()
        .map(|k| format!("{}{}", title(&k.id), if k.descending { "↓" } else { "↑" }))
        .collect::<Vec<_>>()
        .join(", ")
}
pub(super) fn sort_keys(sort: &[(String, bool)]) -> Vec<SortKey> {
    sort.iter()
        .map(|(id, descending)| SortKey {
            id: id.clone(),
            descending: *descending,
        })
        .collect()
}

impl Preview {
    pub fn build(
        base: &Settings,
        profile: &Profile,
        selected: &BTreeSet<String>,
        groups: [PaneId; 2],
        fonts: &HashSet<String>,
        replacement: Option<&str>,
    ) -> Self {
        let mut draft = base.clone();
        let mut changes = Vec::new();
        let mut skipped = Vec::new();
        for row in &profile.settings {
            if !selected.contains(&row.section) {
                continue;
            }
            let key = format!("[{}] {}", row.section, row.key);
            let dark = row.section == "colorsdark";
            let (before, after) = match &row.change {
                Change::Flag(field, v) => change_flag(&mut draft, field, *v, dark, groups),
                Change::Color(field, color) => {
                    let before = *color_field(colors(&mut draft.columns, dark), field);
                    draft.edit_columns(None, |c| *color_field(colors(c, dark), field) = *color);
                    (show_color(before), show_color(*color))
                }
                Change::Font(family) => {
                    let family = if fonts.contains(&family.to_lowercase()) {
                        family.clone()
                    } else if let Some(alternate) =
                        replacement.filter(|f| fonts.contains(&f.to_lowercase()))
                    {
                        alternate.to_owned()
                    } else {
                        skipped.push(format!(
                            "{key} · {family} · {}",
                            label("import_font_missing")
                        ));
                        continue;
                    };
                    let before = draft
                        .columns
                        .font_family
                        .clone()
                        .unwrap_or_else(|| label("import_default"));
                    draft.edit_columns(None, |c| c.font_family = Some(family.clone()));
                    (before, family)
                }
                Change::Size(n) | Change::Weight(n) => {
                    let size = matches!(&row.change, Change::Size(_));
                    let old = if size {
                        draft.columns.font_size
                    } else {
                        draft.columns.font_weight
                    };
                    draft.edit_columns(None, |c| {
                        if size {
                            c.font_size = Some(*n)
                        } else {
                            c.font_weight = Some(*n)
                        }
                    });
                    (
                        old.map(|v| v.to_string())
                            .unwrap_or_else(|| label("import_default")),
                        n.to_string(),
                    )
                }
                Change::Widths(values) => {
                    let old = widths(&draft.columns.local);
                    draft.edit_columns(None, |c| {
                        for (id, width) in values {
                            c.local.set_width(id, *width);
                        }
                    });
                    (old, widths(&draft.columns.local))
                }
                Change::Set(name, fields) => {
                    let mut set = ColumnSet::default();
                    for c in &mut set.fields {
                        c.visible = c.id == "name" || fields.iter().any(|(id, _)| *id == c.id);
                    }
                    set.fields.sort_by_key(|c| {
                        fields
                            .iter()
                            .position(|(id, _)| *id == c.id)
                            .unwrap_or(usize::MAX)
                    });
                    for (id, width) in fields {
                        if let Some(n) = width {
                            set.set_width(id, *n);
                        }
                    }
                    let before = draft
                        .columns
                        .named
                        .get(name)
                        .map(widths)
                        .unwrap_or_else(|| label("import_new"));
                    draft.edit_columns(None, |c| {
                        c.named.insert(name.clone(), set.clone());
                    });
                    (before, format!("{name} · {}", widths(&set)))
                }
                Change::ColumnView(side, name) => {
                    let group = groups[*side];
                    let columns = draft.columns_for(group);
                    let Some(set) = columns.named.get(name) else {
                        skipped.push(format!("{key} · {}", label("import_missing_set")));
                        continue;
                    };
                    draft.edit_columns(Some(group), |c| c.local = set.clone());
                    (widths(&columns.local), name.clone())
                }
                Change::Sort(side, sort) => {
                    let group = groups[*side];
                    let old = order(&draft.columns_for(group).local.sort);
                    let keys = sort_keys(sort);
                    draft.edit_columns(Some(group), |c| c.local.sort = keys.clone());
                    (old, order(&keys))
                }
                Change::View(side, _) | Change::Tree(side) => {
                    use itinavis_files_ui::Navigation;
                    let group = groups[*side];
                    let old = label(
                        match draft
                            .pane_options(group)
                            .navigation
                            .unwrap_or(draft.startup.navigation)
                        {
                            Navigation::Tree => "nav_tree",
                            Navigation::Columns => "nav_columns",
                            _ if draft.columns_for(group).local.brief => "menu_brief",
                            _ => "detail_mode",
                        },
                    );
                    let mode = if let Change::View(_, brief) = &row.change {
                        draft.edit_panes(Some(group), |o| o.navigation = Some(Navigation::Panels));
                        draft.edit_columns(Some(group), |c| {
                            c.local.brief = *brief;
                            c.local.layout = itinavis_files_ui::FileLayout::List;
                        });
                        if *brief { "menu_brief" } else { "detail_mode" }
                    } else {
                        draft.edit_panes(Some(group), |o| o.navigation = Some(Navigation::Tree));
                        "nav_tree"
                    };
                    (old, label(mode))
                }
                Change::Tabs(side, tabs) => {
                    let old = draft.imported.tabs[*side].len();
                    draft.imported.tabs[*side] = tabs.clone();
                    (old.to_string(), tabs.len().to_string())
                }
            };
            let extra = match &row.change {
                Change::Flag(id, _) | Change::Color(id, _) => format!(
                    " · {}",
                    label(if *id == "always_root" {
                        "pref_always_root"
                    } else {
                        id
                    })
                ),
                _ => String::new(),
            };
            changes.push(format!("{key}{extra}    {before}  →  {after}"));
        }
        Self {
            draft,
            changes,
            skipped,
        }
    }
}
