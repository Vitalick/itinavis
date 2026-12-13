use super::*;

fn order(value: &str, descending: bool) -> Option<(String, bool)> {
    let id = match value {
        "0" => "name",
        "1" => "extension",
        "2" => "size",
        "3" => "modified",
        _ => return None,
    };
    Some((id.into(), descending))
}

fn tab(path: &str) -> Option<Tab> {
    let path = path.trim().trim_matches('"');
    if path.is_empty()
        || path.len() > 32768
        || path.contains("://")
        || path.chars().any(char::is_control)
    {
        return None;
    }
    Some(Tab {
        path: path.to_owned(),
        ..Default::default()
    })
}
fn lock(tab: &mut Tab, flag: &str) {
    tab.pinned = matches!(flag, "1" | "2");
    tab.locked = flag == "1";
}

impl Profile {
    fn sorting(
        &mut self,
        section: &str,
        key: &str,
        value: &str,
        reverse: &str,
        extra: Option<&str>,
    ) -> Vec<(String, bool)> {
        let Some(primary) = boolean(reverse).and_then(|b| order(value, b)) else {
            self.note(
                section,
                key,
                if value == "4" {
                    Reason::Partial
                } else {
                    Reason::Invalid
                },
            );
            return Vec::new();
        };
        let mut sort = vec![primary];
        for id in extra
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if let Some(pair) = id
                .parse::<i32>()
                .ok()
                .and_then(|n| order(&n.unsigned_abs().checked_sub(1)?.to_string(), n < 0))
            {
                if !sort.iter().any(|(s, _)| s == &pair.0) {
                    sort.push(pair);
                }
            } else {
                self.note(section, key, Reason::Partial);
            }
        }
        sort
    }
    pub(super) fn pane(
        &mut self,
        side: usize,
        name: &str,
        active: Option<&Section>,
        others: Option<&Section>,
        names: &BTreeMap<usize, String>,
    ) {
        let section = format!("{name}tabs");
        let mut saved = Vec::new();
        let mut index = 0;
        if let Some(others) = others {
            index = others
                .get("activetab")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let ordered = others
                .iter()
                .filter_map(|(k, v)| Some((k.strip_suffix("_path")?.parse::<usize>().ok()?, v)))
                .collect::<BTreeMap<_, _>>();
            if ordered.len() > 256 {
                self.note(&section, "tabs", Reason::Partial);
            }
            for key in others.keys() {
                if !matches!(key.as_str(), "activetab" | "activecaption" | "activelocked")
                    && !key.split_once('_').is_some_and(|(n, f)| {
                        n.parse::<usize>().is_ok()
                            && matches!(f, "path" | "options" | "caption" | "filter")
                    })
                {
                    self.note(&section, key, Reason::Unknown);
                }
            }
            for (id, path) in ordered.into_iter().take(256) {
                let Some(mut tab) = tab(path) else {
                    self.note(&section, &format!("{id}_path"), Reason::Invalid);
                    continue;
                };
                tab.title = others
                    .get(&format!("{id}_caption"))
                    .cloned()
                    .unwrap_or_default();
                tab.filter = others
                    .get(&format!("{id}_filter"))
                    .cloned()
                    .unwrap_or_default();
                if let Some(options) = others.get(&format!("{id}_options")) {
                    let values = options.split('|').collect::<Vec<_>>();
                    if let [view, sort, reverse, _, archive, locked, ..] = values.as_slice() {
                        tab.tree = *view == "2";
                        if !matches!(*archive, "" | "0")
                            || !matches!(*view, "0" | "1" | "2")
                            || !matches!(*locked, "0" | "1" | "2")
                            || values.get(6).is_some_and(|v| !matches!(*v, "" | "0"))
                            || values.iter().skip(8).any(|s| !s.is_empty())
                        {
                            self.note(&section, &format!("{id}_options"), Reason::Partial);
                        }
                        tab.brief = boolean(view).map(|detail| !detail);
                        tab.sort = self.sorting(
                            &section,
                            &format!("{id}_options"),
                            sort,
                            reverse,
                            values.get(7).copied(),
                        );
                        lock(&mut tab, locked);
                    } else {
                        self.note(&section, &format!("{id}_options"), Reason::Invalid);
                    }
                }
                saved.push(tab);
            }
        }
        if let Some(active) = active {
            let mut brief = None;
            if let Some(view) = active.get("showalldetails") {
                brief = boolean(view).map(|b| !b);
                match brief {
                    Some(b) => self.add(name, "showalldetails", Change::View(side, b)),
                    None if view == "2" => self.add(name, "showalldetails", Change::Tree(side)),
                    None => self.note(name, "showalldetails", Reason::Partial),
                }
            }
            if let Some(v) = active.get("specialview")
                && v != "0"
            {
                if brief == Some(false)
                    && let Some(set) = v.parse::<usize>().ok().and_then(|n| names.get(&n))
                {
                    self.add(name, "specialview", Change::ColumnView(side, set.clone()));
                } else {
                    self.note(name, "specialview", Reason::Partial);
                }
            }
            let sort = if let Some(value) = active.get("sortorder") {
                let reverse = active
                    .get("negative sortorder")
                    .or_else(|| active.get("negativesortorder"))
                    .or_else(|| active.get("negative"))
                    .map_or("0", String::as_str);
                self.sorting(
                    name,
                    "sortorder",
                    value,
                    reverse,
                    active.get("addsortorders").map(String::as_str),
                )
            } else {
                if active.contains_key("addsortorders") {
                    self.note(name, "addsortorders", Reason::Partial);
                }
                Vec::new()
            };
            if active
                .get("show")
                .is_some_and(|v| !matches!(v.as_str(), "1" | "3"))
            {
                self.note(name, "show", Reason::Partial);
            }
            if !sort.is_empty() {
                self.add(name, "sortorder", Change::Sort(side, sort.clone()));
            }
            if let Some(path) = active.get("path") {
                if let Some(mut tab) = tab(path) {
                    tab.active = true;
                    tab.brief = brief;
                    tab.tree = active.get("showalldetails").is_some_and(|s| s == "2");
                    tab.sort = sort;
                    if active.get("show").is_some_and(|v| v == "3") {
                        tab.filter = active.get("userspec").cloned().unwrap_or_default();
                    }
                    if let Some(values) = others {
                        tab.title = values.get("activecaption").cloned().unwrap_or_default();
                        if let Some(flag) = values.get("activelocked") {
                            lock(&mut tab, flag);
                        }
                    }
                    saved.retain(|t| {
                        t.path != tab.path || t.title != tab.title || t.filter != tab.filter
                    });
                    saved.insert(index.min(saved.len()), tab);
                } else {
                    self.note(name, "path", Reason::Invalid);
                }
            }
            for key in active.keys() {
                if !matches!(
                    key.as_str(),
                    "showalldetails"
                        | "specialview"
                        | "path"
                        | "sortorder"
                        | "negative sortorder"
                        | "negativesortorder"
                        | "negative"
                        | "addsortorders"
                        | "show"
                        | "userspec"
                ) {
                    self.note(name, key, Reason::Unknown);
                }
            }
        }
        if !saved.is_empty() {
            self.add(&section, "tabs", Change::Tabs(side, saved));
        }
    }
}
