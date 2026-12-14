//! Match masks against paths relative to each search root. Prefixes and
//! directory traversal filters are kept separate from file-name matches.
use super::*;
use regex::{Regex, RegexBuilder};

#[derive(Default)]
struct Patterns {
    entries: Vec<String>,
    folders: Vec<String>,
    root_only: bool,
}

impl Patterns {
    fn parse(&mut self, input: &str) -> Result<(), &'static str> {
        for part in input.split(';') {
            let multi = part.contains(['*', '?', '\\', '/']);
            let mut quoted = false;
            let mut word = String::new();
            for c in part.trim().chars() {
                if c == '"' {
                    quoted = !quoted;
                } else if multi && c.is_whitespace() && !quoted {
                    self.add(&word);
                    word.clear();
                } else {
                    word.push(c);
                }
            }
            if quoted {
                return Err("search_bad_mask");
            }
            self.add(&word);
        }
        Ok(())
    }

    fn add(&mut self, token: &str) {
        if token.is_empty() {
            return;
        }
        let path = token.replace('\\', "/");
        if path == "/" {
            self.root_only = true;
            return;
        }
        let directory = path.ends_with('/');
        let mut pattern = String::from(if path.starts_with('/') {
            r"\A"
        } else {
            r"(?:\A|/)"
        });
        let value = path.trim_matches('/');
        if !path.contains(['*', '?', '/']) && !path.contains('.') {
            pattern.push_str("[^/]*");
            pattern.push_str(&regex::escape(value));
            pattern.push_str("[^/]*");
        } else {
            for (ix, part) in value.split('/').enumerate() {
                if ix > 0 {
                    pattern.push('/');
                }
                match part {
                    "**" if ix > 0 => {
                        pattern.pop();
                        pattern.push_str("(?:/[^/]+)*");
                    }
                    "**" => pattern.push_str(".*"),
                    "*.*" => pattern.push_str("[^/]*"),
                    part => pattern.push_str(
                        &regex::escape(part)
                            .replace(r"\*", "[^/]*")
                            .replace(r"\?", "[^/]"),
                    ),
                }
            }
        }
        pattern.push_str(r"\z");
        if directory {
            self.folders.push(pattern)
        } else {
            self.entries.push(pattern)
        }
    }
}

pub(super) struct Masks {
    names: Option<Regex>,
    excluded: Option<Regex>,
    enter: Option<Regex>,
    skip: Option<Regex>,
    root_only: bool,
    skip_root: bool,
    regex: bool,
}

impl Masks {
    pub(super) fn compile(
        pattern: &str,
        exclude: &str,
        regex: bool,
        case: bool,
    ) -> Result<Self, &'static str> {
        let mut yes = Patterns::default();
        let mut no = Patterns::default();
        if regex {
            if !pattern.is_empty() {
                yes.entries.push(pattern.to_owned());
            }
        } else {
            let (include, excluded) = pattern.split_once('|').unwrap_or((pattern, ""));
            yes.parse(include)?;
            no.parse(excluded)?;
        }
        no.parse(exclude)?;
        let build = |list: Vec<String>| {
            if list.is_empty() {
                return Ok(None);
            }
            RegexBuilder::new(&list.join("|"))
                .case_insensitive(!case)
                .dot_matches_new_line(true)
                .size_limit(4 << 20)
                .build()
                .map(Some)
                .map_err(|_| "search_bad_mask")
        };
        Ok(Self {
            names: build(yes.entries)?,
            excluded: build(no.entries)?,
            enter: build(yes.folders)?,
            skip: build(no.folders)?,
            root_only: yes.root_only,
            skip_root: no.root_only,
            regex,
        })
    }

    pub(super) fn matches(&self, relative: &Path) -> bool {
        let Some(name) = relative.file_name() else {
            return false;
        };
        if self.skip_root && relative.components().count() == 1 {
            return false;
        }
        if self.names.is_none() && self.excluded.is_none() {
            return true;
        }
        let path = relative.to_string_lossy().replace('\\', "/");
        self.names.as_ref().is_none_or(|r| {
            if self.regex {
                r.is_match(&name.to_string_lossy())
            } else {
                r.is_match(&path)
            }
        }) && !self.excluded.as_ref().is_some_and(|r| r.is_match(&path))
    }

    pub(super) fn descend(&self, relative: &Path) -> bool {
        if self.root_only {
            return false;
        }
        if self.enter.is_none() && self.skip.is_none() {
            return true;
        }
        let path = relative.to_string_lossy().replace('\\', "/");
        self.enter.as_ref().is_none_or(|r| r.is_match(&path))
            && !self.skip.as_ref().is_some_and(|r| r.is_match(&path))
    }
}
