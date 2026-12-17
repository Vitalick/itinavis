use super::*;
use regex::RegexBuilder;
use std::{
    ops::Range,
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq)]
enum Outcome {
    Match(Range<usize>),
    Changed(String, usize),
}

fn search(
    text: &str,
    pattern: &str,
    start: usize,
    replacement: Option<&str>,
) -> Result<Outcome, &'static str> {
    if pattern.is_empty() || pattern.len() > 4096 {
        return Err("editor.search.invalid_pattern");
    }
    let re = RegexBuilder::new(pattern)
        .size_limit(1024 * 1024)
        .build()
        .map_err(|_| "editor.search.invalid_pattern")?;
    let Some(value) = replacement else {
        return re
            .find_at(text, start.min(text.len()))
            .or_else(|| re.find(text))
            .map(|hit| Outcome::Match(hit.range()))
            .ok_or("editor.search.no_matches");
    };
    let mut result = String::new();
    let mut previous = 0;
    let mut n = 0;
    let clock = Instant::now();
    for hit in re.find_iter(text) {
        let prefix = &text[previous..hit.start()];
        if n >= 100_000
            || result.len() + prefix.len() + value.len() > 4 * 1024 * 1024
            || clock.elapsed() > Duration::from_secs(3)
        {
            return Err("editor.search.replace_limit");
        }
        result.push_str(prefix);
        result.push_str(value);
        n += 1;
        previous = hit.end();
    }
    if n == 0 {
        return Err("editor.search.no_matches");
    }
    result.push_str(&text[previous..]);
    if result.len() > 4 * 1024 * 1024 || result.lines().count() > 50_000 {
        return Err("editor.search.replace_limit");
    }
    Ok(Outcome::Changed(result, n))
}

impl Documents {
    pub(super) fn regex(&mut self, replace: bool, win: &mut Window, cx: &mut Context<Self>) {
        let tab = &self.tabs[self.active];
        if self.busy || replace && !tab.writable() {
            return;
        }
        let field = cx.new(|cx| {
            InputState::new(win, cx)
                .default_value(tab.pattern.clone())
                .placeholder(label("editor.search.pattern"))
        });
        let other =
            cx.new(|cx| InputState::new(win, cx).placeholder(label("editor.search.literal")));
        let weak = cx.weak_entity();
        let id = tab.input.entity_id();
        let focus = field.clone();
        let key = if replace {
            "editor.search.regex_replace"
        } else {
            "editor.search.regex"
        };
        win.open_alert_dialog(cx, move |dlg, _, _| {
            let weak = weak.clone();
            let query = field.clone();
            let value = other.clone();
            dlg.confirm()
                .title(label(key))
                .footer(commands::buttons(key))
                .child(
                    Input::new(&field)
                        .cleanable(true)
                        .aria_label(label("editor.search.pattern")),
                )
                .when(replace, |d| {
                    d.child(Input::new(&other).aria_label(label("editor.search.literal")))
                        .child(label("editor.search.literal_hint"))
                })
                .on_ok(move |_, win, cx| {
                    let pattern = query.read(cx).value().to_string();
                    let replacement = replace.then(|| value.read(cx).value().to_string());
                    let _ = weak.update(cx, |ed, cx| {
                        let tab = &mut ed.tabs[ed.active];
                        if ed.busy || tab.input.entity_id() != id || replace && !tab.writable() {
                            return;
                        }
                        tab.pattern = pattern.clone();
                        let ix = ed.active;
                        let text = tab.input.read(cx).value();
                        let start = tab.input.read(cx).selected_range().end;
                        let job = cx.background_spawn(async move {
                            search(&text, &pattern, start, replacement.as_deref())
                        });
                        ed.busy = true;
                        cx.notify();
                        cx.spawn_in(win, async move |owner, cx| {
                            let result = job.await;
                            let _ = owner.update_in(cx, |ed, win, cx| {
                                ed.busy = false;
                                if ed.tabs[ix].input.entity_id() != id {
                                    cx.notify();
                                    return;
                                }
                                let input = &ed.tabs[ix].input;
                                ed.notice = match result {
                                    Ok(Outcome::Match(hit)) => {
                                        input.update(cx, |s, cx| s.set_selected_range(hit, cx));
                                        String::new()
                                    }
                                    Ok(Outcome::Changed(text, n)) => {
                                        input.update(cx, |s, cx| s.replace_all(text, win, cx));
                                        format!("{} · {n}", label("editor.search.replacements"))
                                    }
                                    Err(message) => label(message),
                                };
                                if ix == ed.active {
                                    win.focus(&input.focus_handle(cx), cx)
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    });
                    true
                })
        });
        win.on_next_frame(move |win, cx| focus.update(cx, |s, cx| s.focus(win, cx)));
    }
}

#[cfg(test)]
mod tests {
    use super::{Outcome, search};
    #[test]
    fn search_wraps_and_uses_utf8_offsets() {
        let text = "аaбa";
        assert_eq!(search(text, "a", 3, None), Ok(Outcome::Match(5..6)));
        assert_eq!(search(text, "a", 6, None), Ok(Outcome::Match(2..3)));
        assert_eq!(
            search(text, "[", 0, None),
            Err("editor.search.invalid_pattern")
        );
        assert_eq!(
            search(text, "xyz", 0, None),
            Err("editor.search.no_matches")
        );
    }
    #[test]
    fn replacement_is_literal_and_bounded() {
        assert_eq!(
            search("A12\nB3", r"\d+", 0, Some("$1")),
            Ok(Outcome::Changed("A$1\nB$1".into(), 2))
        );
        assert_eq!(
            search(&"x".repeat(5000), "x", 0, Some(&"y".repeat(1000))),
            Err("editor.search.replace_limit")
        );
    }
}
