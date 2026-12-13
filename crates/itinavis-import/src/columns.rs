use super::*;

fn logical(px: u32, dpi: u16) -> Option<u16> {
    let dpi = if (48..=768).contains(&dpi) {
        u32::from(dpi)
    } else {
        96
    };
    let width = px.checked_mul(96)?.checked_add(dpi / 2)? / dpi;
    (1..=1600).contains(&width).then_some(width as u16)
}

fn field(text: &str) -> Option<&'static str> {
    let s = text.trim().to_ascii_lowercase();
    let name = s.strip_prefix("[=tc.")?.strip_suffix(']')?;
    match name {
        "name" | "fullname" => Some("name"),
        "ext" | "extension" => Some("extension"),
        "size" | "size.bytes" | "size.kbytes" | "size.mbytes" => Some("size"),
        "writedate" | "writetime" | "writedatetime" | "modificationdate" => Some("modified"),
        "attributes" | "attr" => Some("attributes"),
        "owner" => Some("owner"),
        "group" => Some("group"),
        "permissions" => Some("permissions"),
        _ => None,
    }
}

fn parts(s: &str) -> impl Iterator<Item = &str> {
    s.trim_end_matches("\\n").split("\\n").map(str::trim)
}

impl Profile {
    pub(super) fn font(
        &mut self,
        section: &str,
        fields: &Section,
        legacy: Option<&Section>,
        display: Display,
    ) {
        for (k, v) in fields {
            let change = match k.as_str() {
                "fontname" if !v.is_empty() && v.len() <= 128 => Some(Change::Font(v.clone())),
                "fontsize" => v
                    .parse::<u16>()
                    .ok()
                    .filter(|n| (6..=36).contains(n))
                    .map(|pt| Change::Size((pt * 4 + 1) / 3)),
                "fontweight" => v
                    .parse::<u16>()
                    .ok()
                    .filter(|n| (100..=900).contains(n))
                    .map(Change::Weight),
                "fontname" => None,
                "tabstops" | "dpi" | "tabstops_dpi" | "fontdpi" => continue,
                _ => {
                    self.note(section, k, Reason::Unknown);
                    continue;
                }
            };
            if let Some(change) = change {
                self.add(section, k, change);
            } else {
                self.note(section, k, Reason::Invalid);
            }
        }
        let dpi = fields
            .get("tabstops_dpi")
            .or_else(|| fields.get("dpi"))
            .and_then(|n| n.parse().ok())
            .unwrap_or(display.dpi);
        let positions = if let Some(s) = fields.get("tabstops") {
            s.split(',')
                .map(|n| n.trim().parse::<u32>().ok())
                .collect::<Vec<_>>()
        } else if let Some(legacy) = legacy {
            ["0", "1", "3", "4", "6"]
                .iter()
                .map(|k| legacy.get(*k).and_then(|s| s.parse().ok()))
                .collect()
        } else {
            return;
        };
        let [Some(size), Some(date), Some(attr), Some(ext), width, ..] = positions.as_slice()
        else {
            self.note(section, "tabstops", Reason::Invalid);
            return;
        };
        let mut widths = Vec::new();
        let mut partial = false;
        for (name, start, end) in [
            ("name", 0, *ext),
            ("extension", *ext, *size),
            ("size", *size, *date),
            ("modified", *date, *attr),
            ("attributes", *attr, width.unwrap_or(0)),
        ] {
            if let Some(n) = end
                .checked_sub(start)
                .and_then(|n| logical(n, dpi))
                .filter(|n| *n >= if name == "name" { 84 } else { 42 })
            {
                widths.push((name.into(), n));
            } else {
                partial = true;
            }
        }
        if partial {
            self.note(section, "tabstops", Reason::Partial);
        }
        if !widths.is_empty() {
            self.add(section, "tabstops", Change::Widths(widths));
        }
    }

    pub(super) fn column_sets(&mut self, source: Option<&Section>) -> BTreeMap<usize, String> {
        let mut names = BTreeMap::new();
        let Some(source) = source else {
            return names;
        };
        let section = "customfields";
        let Some(titles) = source.get("titles") else {
            self.note(section, "titles", Reason::Invalid);
            return names;
        };
        let start =
            usize::from(!source.contains_key("contents0") && !source.contains_key("headers0"));
        for (i, title) in titles.split('|').map(str::trim).take(256).enumerate() {
            let index = i + start;
            let key = format!("contents{index}");
            if title.is_empty() || title.len() > 128 || names.values().any(|n| n == title) {
                self.note(section, &key, Reason::Invalid);
                continue;
            }
            let Some(contents) = source.get(&key) else {
                self.note(section, &key, Reason::Invalid);
                continue;
            };
            let headers = source
                .get(&format!("headers{index}"))
                .map_or(0, |s| parts(s).count());
            let dpi = source
                .get(&format!("options{index}"))
                .and_then(|s| s.split('|').nth(2))
                .and_then(|s| s.parse().ok())
                .unwrap_or(96);
            let widths = source
                .get(&format!("widths{index}"))
                .map(|s| {
                    s.split([',', '|'])
                        .map(|n| {
                            n.trim()
                                .parse::<i32>()
                                .ok()
                                .and_then(|n| logical(n.unsigned_abs(), dpi))
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let count = parts(contents).count();
            let fixed = widths.len().saturating_sub(count).min(2);
            let mut columns = vec![("name".to_owned(), if fixed > 0 { widths[0] } else { None })];
            if fixed == 2 {
                columns.push(("extension".to_owned(), widths[1]));
            }
            let mut recognized = false;
            let mut partial =
                (headers != 0 && headers != count) || widths.iter().any(Option::is_none);
            for (ix, expression) in parts(contents).enumerate() {
                if let Some(id) = field(expression) {
                    recognized = true;
                    let width = widths.get(ix + fixed).copied().flatten();
                    if let Some((_, w)) = columns.iter_mut().find(|(k, _)| k == id) {
                        if width.is_some() {
                            *w = width;
                        }
                    } else {
                        columns.push((id.into(), width));
                    }
                } else {
                    partial = true;
                }
            }
            if partial {
                self.note(section, &key, Reason::Partial);
            }
            if !recognized {
                continue;
            }
            names.insert(i + 3, title.to_owned());
            self.add(section, &key, Change::Set(title.to_string(), columns));
        }
        names
    }
}
