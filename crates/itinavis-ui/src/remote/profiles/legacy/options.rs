//! Field selection is independent of the import checkbox. Keep each parsed
//! profile intact so changing a decision never loses its original value.
use super::*;
use gpui_kit::{InteractiveElement, StatefulInteractiveElement};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Login,
    Mode,
    Local,
    Remote,
    Emulation,
    Grid,
    Scrollback,
    Font,
    Size,
    Face,
    Keymap,
    Logging,
    Scheme,
    Ansi,
    Timeout,
    Keepalive,
    KeepaliveMax,
    Delay,
    Compression,
    AddressFamily,
    Forwards,
}

impl Part {
    const APPEARANCE: [Self; 5] = [Self::Font, Self::Size, Self::Face, Self::Scheme, Self::Ansi];

    const ALL: [Self; 21] = [
        Self::Login,
        Self::Mode,
        Self::Local,
        Self::Remote,
        Self::Emulation,
        Self::Grid,
        Self::Scrollback,
        Self::Font,
        Self::Size,
        Self::Face,
        Self::Keymap,
        Self::Logging,
        Self::Scheme,
        Self::Ansi,
        Self::Timeout,
        Self::Keepalive,
        Self::KeepaliveMax,
        Self::Delay,
        Self::Compression,
        Self::AddressFamily,
        Self::Forwards,
    ];

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Login => "ssh.user",
            Self::Mode => "server.connection.connect_mode",
            Self::Local => "server.layout.local",
            Self::Remote => "server.layout.remote",
            Self::Emulation => "terminal.emulation",
            Self::Grid => "legacy.fields.dimensions",
            Self::Scrollback => "server.terminal.scrollback",
            Self::Font => "server.font.title",
            Self::Size => "server.font.size",
            Self::Face => "server.font.style",
            Self::Keymap => "server.terminal.keymap",
            Self::Logging => "server.terminal.logging",
            Self::Scheme => "ssh.profile.scheme",
            Self::Ansi => "legacy.fields.ansi",
            Self::Timeout => "server.transport.timeout",
            Self::Keepalive => "server.transport.keepalive",
            Self::KeepaliveMax => "server.transport.keepalive_max",
            Self::Delay => "server.transport.nodelay",
            Self::Compression => "server.transport.compression",
            Self::AddressFamily => "server.transport.ip_family",
            Self::Forwards => "server.connection.forwards",
        }
    }

    fn present(self, profile: &Profile) -> bool {
        let p = &profile.prefs;
        match self {
            Self::Login => profile.storage.is_none() && !profile.user.is_empty(),
            Self::Mode => p.mode.is_some(),
            Self::Local => p.local_dir.is_some(),
            Self::Remote => {
                p.remote_dir.is_some()
                    || matches!(&profile.storage, Some(Storage::Ftp {url,..}) if url.split('/').nth(3).is_some_and(|s|!s.is_empty()))
            }
            Self::Emulation => p.emulation.is_some(),
            Self::Grid => p.cols.is_some() || p.rows.is_some(),
            Self::Scrollback => p.scrollback.is_some(),
            Self::Font => p.font_family.is_some(),
            Self::Size => p.font_size.is_some(),
            Self::Face => p.face.is_some(),
            Self::Keymap => p.keymap.is_some(),
            Self::Logging => p.logging.is_some(),
            Self::Scheme => {
                p.terminal_scheme.is_some()
                    || p.background.is_some()
                    || p.foreground.is_some()
                    || p.ansi_colors.is_some()
            }
            Self::Ansi => p.ansi_colors.is_some(),
            Self::Timeout => p.connect_timeout_secs.is_some(),
            Self::Keepalive => p.keepalive_secs.is_some(),
            Self::KeepaliveMax => p.keepalive_max.is_some(),
            Self::Delay => p.nodelay.is_some(),
            Self::Compression => p.compression.is_some(),
            Self::AddressFamily => p.address_family.is_some(),
            Self::Forwards => !p.forwards.is_empty(),
        }
    }

    fn remove(self, profile: &mut Profile) {
        let p = &mut profile.prefs;
        match self {
            Self::Login => profile.user.clear(),
            Self::Mode => p.mode = None,
            Self::Local => p.local_dir = None,
            Self::Remote => {
                p.remote_dir = None;
                if let Some(Storage::Ftp { url, .. }) = &mut profile.storage
                    && let Some((end, _)) = url.match_indices('/').nth(2)
                {
                    url.truncate(end + 1);
                }
            }
            Self::Emulation => p.emulation = None,
            Self::Grid => {
                p.cols = None;
                p.rows = None;
            }
            Self::Scrollback => p.scrollback = None,
            Self::Font => p.font_family = None,
            Self::Size => p.font_size = None,
            Self::Face => p.face = None,
            Self::Keymap => p.keymap = None,
            Self::Logging => p.logging = None,
            Self::Scheme => {
                p.terminal_scheme = None;
                p.foreground = None;
                p.background = None;
            }
            Self::Ansi => p.ansi_colors = None,
            Self::Timeout => p.connect_timeout_secs = None,
            Self::Keepalive => p.keepalive_secs = None,
            Self::KeepaliveMax => p.keepalive_max = None,
            Self::Delay => p.nodelay = None,
            Self::Compression => p.compression = None,
            Self::AddressFamily => p.address_family = None,
            Self::Forwards => p.forwards.clear(),
        }
    }
}

impl Choice {
    pub(super) fn effective(&self) -> Option<Profile> {
        let mut p = self.profile.clone()?;
        for part in &self.report.omitted {
            part.remove(&mut p);
        }
        Some(p)
    }
}

struct Row {
    index: usize,
    title: String,
    importing: bool,
    target: bool,
    parts: BTreeSet<Part>,
    omitted: BTreeSet<Part>,
}

struct Options {
    owner: WeakEntity<Preview>,
    rows: Vec<Row>,
    single: Option<usize>,
}

impl Options {
    fn appearance(&self) -> Option<(bool, bool)> {
        let mut present = 0;
        let mut yes = 0;
        let mut total = 0;
        for field in Part::APPEARANCE {
            let (enabled, count) = self.state(field);
            present += usize::from(count > 0);
            yes += enabled;
            total += count;
        }
        (present > 1).then_some((yes == total, yes > 0 && yes < total))
    }

    fn choose(&mut self, part: Option<Part>, on: bool) {
        for row in self.rows.iter_mut().filter(|r| r.target) {
            for &p in row.parts.iter().filter(|&&p| {
                part.is_none_or(|key| key == p || (key == Part::Scheme && p == Part::Ansi))
            }) {
                if on {
                    row.omitted.remove(&p);
                } else {
                    row.omitted.insert(p);
                }
            }
        }
    }

    fn state(&self, part: Part) -> (usize, usize) {
        let mut count = 0;
        let mut enabled = 0;
        for row in self
            .rows
            .iter()
            .filter(|r| r.target && r.parts.contains(&part))
        {
            count += 1;
            enabled += usize::from(!row.omitted.contains(&part));
        }
        (enabled, count)
    }
}

impl Preview {
    pub(super) fn options(&self, single: Option<usize>, win: &mut Window, cx: &mut Context<Self>) {
        let rows = self
            .plan
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, r)| {
                if single.is_some_and(|i| i != index) {
                    return None;
                }
                let p = r.profile.as_ref()?;
                Some(Row {
                    index,
                    title: if r.group.is_empty() {
                        r.name.clone()
                    } else {
                        format!("{}/{}", r.group, r.name)
                    },
                    importing: r.checked,
                    target: single.is_some() || r.checked,
                    parts: Part::ALL
                        .into_iter()
                        .filter(|part| part.present(p))
                        .collect(),
                    omitted: r.report.omitted.clone(),
                })
            })
            .collect();
        let owner = cx.weak_entity();
        let editor = cx.new(|_| Options {
            owner,
            rows,
            single,
        });
        win.open_dialog(cx, move |d, win, cx| {
            crate::controls::import_dialog_layout(d, 0.05, win, cx)
                .title(label("legacy.fields.title"))
                .width(
                    (win.viewport_size().width * 0.94)
                        .min(win.rem_size() * if single.is_some() { 34. } else { 62. }),
                )
                .child(editor.clone())
        });
    }
}

impl Render for Options {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.rows.iter().filter(|r| r.target).count();
        let mut body = div().flex().gap_3().min_h_0().flex_1();
        if self.single.is_none() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap_1()
                    .child(format!("{} · {count}", label("legacy.fields.targets")))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("legacy.fields.scope_hint")),
                    )
                    .child(
                        div().flex().flex_wrap().gap_1().children(
                            [
                                ("server.selection.select_all", Some(true)),
                                ("server.selection.clear_all", Some(false)),
                                ("legacy.fields.checked", None),
                            ]
                            .map(|(key, value)| {
                                Button::new(key)
                                    .xsmall()
                                    .label(label(key))
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        for row in &mut v.rows {
                                            row.target = value.unwrap_or(row.importing);
                                        }
                                        cx.notify();
                                    }))
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id("legacy-targets")
                            .overflow_y_scroll()
                            .min_h_0()
                            .flex_1()
                            .children(self.rows.iter().enumerate().map(|(i, r)| {
                                div().py_1().child(
                                    Checkbox::new(("legacy-target", r.index))
                                        .label(r.title.clone())
                                        .checked(r.target)
                                        .on_change(cx.listener(move |v, on, _, cx| {
                                            v.rows[i].target = *on;
                                            cx.notify();
                                        })),
                                )
                            })),
                    ),
            );
        }
        let fields = div()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .gap_1()
            .when(self.single.is_some(), |d| {
                d.child(self.rows[0].title.clone())
            })
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("legacy.fields.optional")),
            )
            .child(
                div().flex().gap_1().children(
                    [
                        ("legacy.fields.fill_all", true),
                        ("legacy.fields.fill_none", false),
                    ]
                    .map(|(key, on)| {
                        Button::new(key)
                            .xsmall()
                            .label(label(key))
                            .disabled(count == 0)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.choose(None, on);
                                cx.notify();
                            }))
                    }),
                ),
            )
            .when_some(self.appearance(), |d, (all, mixed)| {
                d.child(
                    Checkbox::new("legacy-appearance")
                        .label(label("legacy.fields.appearance"))
                        .checked(all)
                        .mixed(mixed)
                        .on_change(cx.listener(|v, on, _, cx| {
                            for field in Part::APPEARANCE {
                                v.choose(Some(field), *on);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .id("legacy-parts")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .when(
                        count > 0
                            && self
                                .rows
                                .iter()
                                .filter(|r| r.target)
                                .all(|r| r.parts.is_empty()),
                        |d| d.child(label("legacy.fields.no_fields")),
                    )
                    .children(Part::ALL.into_iter().filter_map(|part| {
                        let (yes, n) = self.state(part);
                        if n == 0 {
                            return None;
                        }
                        Some(
                            div()
                                .flex()
                                .py_1()
                                .items_center()
                                .gap_1()
                                .child(
                                    Checkbox::new(("legacy-part", part as usize))
                                        .label(label(part.key()))
                                        .checked(yes == n)
                                        .mixed(yes > 0 && yes < n)
                                        .on_change(cx.listener(move |v, on, _, cx| {
                                            v.choose(Some(part), *on);
                                            cx.notify();
                                        })),
                                )
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("{yes}/{n}")),
                                ),
                        )
                    })),
            )
            .when(self.state(Part::Forwards).1 > 0, |d| {
                d.child(div().text_xs().child(label("legacy.fields.forwards_hint")))
            });
        div()
            .flex()
            .flex_col()
            .text_sm()
            .gap_2()
            .h((win.viewport_size().height * 0.88 - win.rem_size() * 6.).max(px(170.)))
            .child(body.child(fields))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(format!("{} · {count}", label("legacy.fields.only")))
                    .child(div().flex_1())
                    .child(
                        Button::new("legacy-options-cancel")
                            .small()
                            .label(label("common.cancel"))
                            .on_click(|_, win, cx| win.close_dialog(cx)),
                    )
                    .child(
                        Button::new("legacy-options-apply")
                            .small()
                            .primary()
                            .label(label("common.apply"))
                            .on_click(cx.listener(|v, _, win, cx| {
                                win.close_dialog(cx);
                                let _ = v.owner.update(cx, |p, cx| {
                                    for r in &v.rows {
                                        p.plan.rows[r.index].report.omitted.clone_from(&r.omitted);
                                    }
                                    cx.notify();
                                    if let Some(i) = v.single {
                                        p.review(i, win, cx);
                                    }
                                });
                            })),
                    ),
            )
    }
}
