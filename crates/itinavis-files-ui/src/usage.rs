//! A bounded area chart of the current listing. Only live entries can be opened.
use super::*;
use gpui_kit::component::{
    WindowExt,
    input::{Textarea, TextareaState},
};
use itinavis_analysis::{Issue, Report};
use std::fmt::Write as _;

const MAX_TILES: usize = 24;

pub(super) struct SizeMap {
    report: Report,
    tiles: Vec<Tile>,
}

pub(super) struct PartialScan {
    root: PathBuf,
    skipped: u64,
    issues: Vec<Issue>,
}

impl PartialScan {
    pub(super) fn new(root: &Path, report: &mut Report) -> Self {
        Self {
            root: root.to_owned(),
            skipped: report.progress.skipped,
            issues: std::mem::take(&mut report.issues),
        }
    }

    pub(super) fn button(&self, cx: &Context<FilePane>) -> Button {
        Button::new("scan-details")
            .ghost()
            .small()
            .icon(assets::IconName::TriangleAlert)
            .label(format!("{} · {}…", label("scan_skipped"), self.skipped))
            .tooltip(format!("{}  Ctrl+Shift+E", label("scan_details")))
            .on_click(cx.listener(|pane, _, win, cx| pane.scan_details(win, cx)))
    }
}

impl FilePane {
    pub(super) fn path_label(&self, path: &Path) -> SharedString {
        if self.folder.source.is_remote() {
            path.to_string_lossy().replace('\\', "/").into()
        } else {
            path.to_string_lossy().into()
        }
    }

    /// Show the last partial scan's skipped count and available path errors.
    pub fn scan_details(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(partial) = &self.partial else { return };
        let mut text = self.path_label(&partial.root).to_string();
        if partial.issues.is_empty() {
            text.push_str("\n\n");
            text.push_str(&label("scan_no_paths"));
        } else {
            if partial.skipped > partial.issues.len() as u64 {
                let _ = write!(
                    text,
                    "\n{} · {}",
                    label("scan_sample"),
                    partial.issues.len()
                );
            }
            for issue in &partial.issues {
                let _ = write!(
                    text,
                    "\n\n{}\n{}",
                    self.path_label(&issue.path),
                    issue.error
                );
            }
        }
        let title = format!("{} · {}", label("partial"), partial.skipped);
        let details = cx.new(|cx| TextareaState::new(window, cx).rows(9).default_value(text));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title(title.clone()).child(
                Textarea::new(&details)
                    .aria_label(label("scan_details"))
                    .readonly(true),
            )
        });
    }
}

#[derive(Default, Debug, Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

struct Tile {
    path: Option<PathBuf>,
    size: u64,
    rect: Rect,
}

// Split the longer axis near half the bytes, keeping each tile's area proportional.
fn partition(tiles: &mut [Tile], total: u64, rect: Rect) {
    if tiles.len() == 1 {
        tiles[0].rect = rect;
        return;
    }
    if tiles.is_empty() || total == 0 {
        return;
    }
    let mut split = 1;
    let mut left = tiles[0].size;
    while split < tiles.len() - 1 {
        let next = left + tiles[split].size;
        if next.abs_diff(total - next) >= left.abs_diff(total - left) {
            break;
        }
        left = next;
        split += 1;
    }
    let ratio = (left as f64 / total as f64) as f32;
    let (a, b) = if rect.width * 2.5 >= rect.height {
        let width = rect.width * ratio;
        (
            Rect { width, ..rect },
            Rect {
                x: rect.x + width,
                width: rect.width - width,
                ..rect
            },
        )
    } else {
        let height = rect.height * ratio;
        (
            Rect { height, ..rect },
            Rect {
                y: rect.y + height,
                height: rect.height - height,
                ..rect
            },
        )
    };
    let (first, rest) = tiles.split_at_mut(split);
    partition(first, left, a);
    partition(rest, total - left, b);
}

impl SizeMap {
    pub(super) fn new(entries: &[Entry], report: Report) -> Self {
        let mut map = Self {
            report,
            tiles: Vec::new(),
        };
        map.update(entries);
        map
    }

    pub(super) fn update(&mut self, entries: &[Entry]) {
        let report = &self.report;
        let total = report.progress.bytes;
        let mut largest: Vec<_> = entries
            .iter()
            .filter(|e| e.kind != Kind::Other)
            .filter_map(|e| {
                let size = *report.sizes.get(e.path.file_name()?)?;
                (size > 0).then_some((size, &e.path))
            })
            .collect();
        if largest.len() > MAX_TILES {
            largest.select_nth_unstable_by(MAX_TILES, |a, b| b.cmp(a));
            largest.truncate(MAX_TILES);
        }
        largest.sort_unstable_by(|a, b| b.cmp(a));
        let mut remainder = total;
        let mut tiles = Vec::new();
        for (size, path) in largest {
            let Some(rest) = remainder.checked_sub(size) else {
                break;
            };
            remainder = rest;
            tiles.push(Tile {
                path: Some(path.clone()),
                size,
                rect: Rect::default(),
            });
        }
        if remainder > 0 {
            tiles.push(Tile {
                path: None,
                size: remainder,
                rect: Rect::default(),
            });
            tiles.sort_by_key(|t| std::cmp::Reverse(t.size));
        }
        partition(
            &mut tiles,
            total,
            Rect {
                width: 1.,
                height: 1.,
                ..Rect::default()
            },
        );
        self.tiles = tiles;
    }

    pub fn render(&self, pane: &FilePane, cx: &Context<FilePane>) -> AnyElement {
        let theme = cx.theme();
        let colors = [
            theme.blue,
            theme.cyan,
            theme.green,
            theme.yellow,
            theme.magenta,
        ];
        let exact = pane.options.exact_bytes;
        let total = self.report.progress.bytes;
        let current = pane.current().map(|e| &e.path);
        let tiles = self.tiles.iter().enumerate().map(|(i, tile)| {
            let path = tile.path.clone();
            let selected = path.is_some() && current == path.as_ref();
            let color = if path.is_none() {
                theme.muted_foreground
            } else {
                colors[i % colors.len()]
            };
            let name = path
                .as_deref()
                .and_then(Path::file_name)
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| label("map_other"));
            let share = format!("{}%", decimal(tile.size as f64 * 100. / total as f64));
            let detail = format!("{} · {share}", format_size(tile.size, exact));
            let tooltip = format!("{name} · {detail}");
            let bounds = tile.rect;
            div()
                .id(("size-tile", i))
                .absolute()
                .left(relative(bounds.x))
                .top(relative(bounds.y))
                .w(relative(bounds.width))
                .h(relative(bounds.height))
                .overflow_hidden()
                .border_1()
                .border_color(if selected {
                    theme.link
                } else {
                    theme.background
                })
                .bg(theme
                    .background
                    .blend(color.opacity(if selected { 0.41 } else { 0.23 })))
                .aria_label(tooltip.clone())
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .when_some(path, |d, path| {
                    d.cursor_pointer()
                        .hover(move |d| d.border_color(color))
                        .on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                            if let Some(index) = pane.entries.iter().position(|e| e.path == path) {
                                cx.emit(PaneEvent::Activate);
                                pane.select(index, cx);
                                if event.click_count() == 2 {
                                    pane.open(cx);
                                }
                            }
                        }))
                })
                .when(bounds.width > 0.085 && bounds.height > 0.13, |d| {
                    d.child(
                        div()
                            .p_1()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .text_xs()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .when(bounds.height > 0.26, |d| {
                                d.child(div().truncate().child(if bounds.width < 0.26 {
                                    share
                                } else {
                                    detail
                                }))
                            }),
                    )
                })
        });
        div()
            .flex()
            .flex_col()
            .h(relative(0.42))
            .min_h_0()
            .overflow_hidden()
            .border_t_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("size_map")),
                    )
                    .child(format_size(total, exact))
                    .child(
                        Button::new("dismiss-map")
                            .small()
                            .ghost()
                            .icon(IconName::Close)
                            .tooltip("Esc")
                            .accessibility_label(label("dismiss"))
                            .on_click(cx.listener(|pane, _, _, cx| pane.toggle_map(cx))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx_2()
                    .mb_1()
                    .overflow_hidden()
                    .children(tiles)
                    .when(self.tiles.is_empty(), |d| {
                        d.text_sm()
                            .text_color(theme.muted_foreground)
                            .child(label("map_empty"))
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn proportional_tiles_are_bounded_and_include_unlisted_bytes() {
        let mut report = Report::default();
        let entries = (1..=90)
            .map(|size| {
                let path = PathBuf::from(format!("entry-{size}"));
                report.sizes.insert(path.as_os_str().to_owned(), size);
                report.progress.bytes += size;
                Entry {
                    path,
                    size: Some(size),
                    kind: Kind::File,
                }
            })
            .collect::<Vec<_>>();
        report.progress.bytes += 123;
        let total = report.progress.bytes;
        let mut map = SizeMap::new(&entries, report);
        assert_eq!(map.tiles.len(), MAX_TILES + 1);
        assert_eq!(map.tiles.iter().map(|t| t.size).sum::<u64>(), total);
        for tile in &map.tiles {
            let r = tile.rect;
            assert!((r.width * r.height - tile.size as f32 / total as f32).abs() < 0.00001);
            assert!(
                r.x >= 0. && r.y >= 0. && r.x + r.width <= 1.00001 && r.y + r.height <= 1.00001
            );
        }
        map.update(&entries[..1]);
        assert_eq!(map.tiles.len(), 2);
        assert_eq!(map.tiles[0].size, total - 1);
        assert_eq!(map.tiles[0].path, None);
        assert_eq!(map.tiles[1].path.as_ref(), Some(&entries[0].path));
    }
}
