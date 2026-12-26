//! Match masks against paths relative to each search root. Prefixes and
//! directory traversal filters are kept separate from file-name matches.
use super::*;
use regex::{Regex, RegexBuilder};

#[derive(Default)]
struct Patterns {
    entries: Vec<String>,
    folders: Vec<String>,
    root_only: bool,
    results: bool,
}

// A drive, UNC prefix or an unambiguous directory separator makes this
// a Windows path. In a name, a backslash quotes the next wildcard.
fn normalize_mask(token: &str) -> String {
    let path = token.as_bytes().get(1..3) == Some(b":\\")
        || token.starts_with(r"\\")
        || token
            .split('\\')
            .skip(1)
            .any(|s| !s.starts_with(['*', '?', '+']));
    if path {
        token.replace('\\', "/")
    } else {
        token.to_owned()
    }
}

fn glob(mask: &str, results: bool) -> String {
    let mut pattern = String::new();
    let mut chars = mask.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if results && chars.next_if_eq(&'*').is_some() => {
                if chars.next_if_eq(&'/').is_some() {
                    pattern.push_str("(?:.*/)?");
                } else {
                    pattern.push_str(".*");
                }
            }
            '*' => pattern.push_str("[^/]*"),
            '?' => pattern.push_str("[^/]"),
            '+' => pattern.push_str("[^/]+"),
            '\\' => {
                if let Some(literal) = chars.next() {
                    pattern.push('\\');
                    pattern.push(literal);
                }
            }
            _ => {
                pattern.push_str(&regex::escape(c.encode_utf8(&mut [0; 4])));
            }
        }
    }
    pattern
}

impl Patterns {
    fn parse(&mut self, input: &str, partial: bool) -> Result<(), &'static str> {
        for part in input.split(';') {
            // Pasted paths in the results filter commonly include spaces.
            // Separate multiple path masks with a semicolon in that mode.
            let multi = if normalize_mask(part).contains('/') {
                !self.results
            } else {
                part.contains(['*', '?', '+'])
            };
            let mut quoted = false;
            let mut word = String::new();
            for c in part.trim().chars() {
                if c == '"' {
                    quoted = !quoted;
                } else if multi && c.is_whitespace() && !quoted {
                    self.add(&word, partial);
                    word.clear();
                } else {
                    word.push(c);
                }
            }
            if quoted {
                return Err("search.error.bad_mask");
            }
            self.add(&word, partial);
        }
        Ok(())
    }

    fn add(&mut self, token: &str, partial: bool) {
        if token.is_empty() {
            return;
        }
        let path = normalize_mask(token);
        // A flat result list has no traversal step. "sub/" must narrow the
        // list to paths containing that directory, including nested hits.
        if self.results && path.contains('/') {
            let glob = glob(&path, true);
            self.entries.push(if partial {
                glob
            } else if path.starts_with('/') {
                format!(r"\A{glob}\z")
            } else {
                format!(r"(?:\A|/){glob}\z")
            });
            return;
        }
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
        // Add implicit stars only after tokenizing. Keep directory traversal
        // rules, path anchors, ** and the special *.* mask intact.
        let partial = partial && !directory;
        if partial && !value.starts_with('*') {
            pattern.push_str("[^/]*");
        }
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
                part => pattern.push_str(&glob(part, false)),
            }
        }
        if partial && (!value.ends_with('*') || value.ends_with(r"\*")) {
            pattern.push_str("[^/]*");
        }
        pattern.push_str(r"\z");
        if directory {
            self.folders.push(pattern)
        } else {
            self.entries.push(pattern)
        }
    }
}

enum MatchTarget {
    Name,
    Path,
    WindowsPath,
}

pub(crate) struct Masks {
    names: Option<Regex>,
    excluded: Option<Regex>,
    enter: Option<Regex>,
    skip: Option<Regex>,
    root_only: bool,
    skip_root: bool,
    target: MatchTarget,
}

impl Masks {
    pub(crate) fn compile(
        pattern: &str,
        exclude: &str,
        regex: bool,
        case: bool,
        partial: bool,
    ) -> Result<Self, &'static str> {
        if pattern.len() > 4096 || exclude.len() > 4096 {
            return Err("search.error.too_long");
        }
        let mut yes = Patterns::default();
        let mut no = Patterns::default();
        if regex {
            if !pattern.is_empty() {
                yes.entries.push(pattern.to_owned());
            }
        } else {
            let (include, excluded) = pattern.split_once('|').unwrap_or((pattern, ""));
            yes.parse(include, partial)?;
            no.parse(excluded, partial)?;
        }
        no.parse(exclude, partial && !regex)?;
        Self::build(yes, no, case, regex)
    }

    pub(super) fn for_results(pattern: &str, mode: FilterMode) -> Result<Self, &'static str> {
        if pattern.len() > 4096 {
            return Err("search.error.too_long");
        }
        if mode.regex {
            // Keep the expression unchanged, including escaped characters.
            // Normalize separators on the candidate instead.
            let mut masks = Self::compile(pattern, "", true, mode.case, false)?;
            masks.target = if pattern.contains(r"\\") {
                MatchTarget::WindowsPath
            } else if pattern.contains('/') {
                MatchTarget::Path
            } else {
                MatchTarget::Name
            };
            return Ok(masks);
        }
        let parse = |text| {
            let mut patterns = Patterns {
                results: true,
                ..Default::default()
            };
            patterns.parse(text, mode.partial)?;
            Ok::<_, &'static str>(patterns)
        };
        let (yes, no) = pattern.split_once('|').unwrap_or((pattern, ""));
        Self::build(parse(yes)?, parse(no)?, mode.case, false)
    }

    fn build(
        yes: Patterns,
        no: Patterns,
        case: bool,
        name_regex: bool,
    ) -> Result<Self, &'static str> {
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
                .map_err(|_| "search.error.bad_mask")
        };
        Ok(Self {
            names: build(yes.entries)?,
            excluded: build(no.entries)?,
            enter: build(yes.folders)?,
            skip: build(no.folders)?,
            root_only: yes.root_only,
            skip_root: no.root_only,
            target: if name_regex {
                MatchTarget::Name
            } else {
                MatchTarget::Path
            },
        })
    }

    pub(crate) fn matches(&self, relative: &Path) -> bool {
        let Some(name) = relative.file_name() else {
            return false;
        };
        if self.skip_root && relative.components().count() == 1 {
            return false;
        }
        if self.names.is_none() && self.excluded.is_none() {
            return true;
        }
        let path = relative.to_string_lossy();
        let path = if path.contains('\\') {
            std::borrow::Cow::Owned(path.replace('\\', "/"))
        } else {
            path
        };
        self.names.as_ref().is_none_or(|r| match self.target {
            MatchTarget::Name => r.is_match(&name.to_string_lossy()),
            MatchTarget::Path => r.is_match(&path),
            MatchTarget::WindowsPath => r.is_match(&path.replace('/', "\\")),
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

#[cfg(test)]
mod tests {
    use super::{Masks, Path};
    use crate::FilterMode;
    use crate::search::Rules;

    #[test]
    fn legacy_filters_retain_partial_and_exact_matching() {
        for partial in [true, false] {
            let json = format!(r#"{{"partial":{partial},"regex":false}}"#);
            let mode: FilterMode = serde_json::from_str(&json).unwrap();
            assert_eq!(mode.partial, partial);
            assert!(!mode.case);
            let masks = Masks::compile("*.txt", "", mode.regex, mode.case, mode.partial).unwrap();
            assert_eq!(
                masks.matches(std::path::Path::new("report.txt.bak")),
                partial
            );
        }
    }

    #[test]
    fn new_searches_default_to_partial_and_saved_masks_keep_their_mode() {
        let current = Rules::default();
        assert!(current.partial && !current.name_regex);
        let restored: Rules =
            serde_json::from_slice(&serde_json::to_vec(&current).unwrap()).unwrap();
        assert_eq!(restored, current);
        let legacy: Rules = serde_json::from_str(r#"{"case":true}"#).unwrap();
        assert!(legacy.case && !legacy.partial);
    }

    #[test]
    fn implicit_stars_wrap_each_mask_without_crossing_directories() {
        let result = |pattern, partial, name: &str| {
            Masks::compile(pattern, "", false, false, partial)
                .unwrap()
                .matches(Path::new(name))
        };
        for (mask, name) in [
            ("abc", "xyzABC.txt"),
            ("file.txt", "myfile.txt.gz"),
            ("read*;*.js", "index.js.map"),
            ("file?.txt", "testFileЯ.txt.bak"),
            ("\"a b*.txt\" ; *.go", "my a b file.txt.old"),
        ] {
            assert!(result(mask, true, name), "{mask}");
            assert!(!result(mask, false, name), "{mask}");
        }
        assert!(result("*abc*", false, "xyzABC.txt"));
        assert!(result("abc", false, "nested/AbC"));
        assert!(!result("abc", true, "nested/abc/README"));
        assert!(!result("*.rs | test", true, "new_test.rs"));
        assert!(result("*.rs | test", false, "new_test.rs"));
    }

    #[test]
    fn escaped_wildcards_and_windows_paths_work_in_both_name_filters() {
        for (mask, name, expected) in [
            ("log*.txt", "log.txt", true),
            ("log+.txt", "log.txt", false),
            ("log+.txt", "log12.txt", true),
            ("log?.txt", "log12.txt", false),
            ("log?.txt", "logЯ.txt", true),
            (r"C\+\+.txt", "C++.txt", true),
            (r"C\+\+.txt", "C11.txt", false),
            (r"ab\*\?.txt", "ab*?.txt", true),
            (r"ab\*\?.txt", "abc.txt", false),
            (r"*.md;*.txt | C\+\+.txt", "C++.txt", false),
            (r"*.md;*.txt | C\+\+.txt", "C11.txt", true),
            ("*.txt", "report.txt.bak", false),
        ] {
            let path = Path::new(name);
            let search = Masks::compile(mask, "", false, false, false).unwrap();
            let results = Masks::for_results(mask, FilterMode::EXACT).unwrap();
            assert_eq!(search.matches(path), expected, "{mask} on {name}");
            assert_eq!(results.matches(path), expected, "{mask} on {name}");
        }
        let path = Path::new(r"C:\logs\report.txt");
        let matches = |mask, mode| Masks::for_results(mask, mode).unwrap().matches(path);
        assert!(matches(r"C:\logs\*.txt", FilterMode::EXACT));
        assert!(matches(r"C:\logs\+.txt", FilterMode::EXACT));
        assert!(!matches(
            r"C:\logs\*.TXT",
            FilterMode {
                case: true,
                ..FilterMode::EXACT
            }
        ));
        assert!(
            Masks::for_results(r"\*", FilterMode::default())
                .unwrap()
                .matches(Path::new("x*y"))
        );
    }

    #[test]
    fn regex_has_no_implicit_wildcards_and_invalid_patterns_are_rejected() {
        let m = Masks::compile(r"^(a|b)\.rs$", "", true, false, true).unwrap();
        assert!(m.matches(Path::new("x/B.rs")));
        assert!(!m.matches(Path::new("x/ab.rs")));
        assert!(Masks::compile("[", "", true, false, true).is_err());
        assert!(Masks::compile("\"oops", "", false, false, true).is_err());
    }
}
