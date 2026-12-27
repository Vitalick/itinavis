//! Tooltips and drag windows read the parser without mounting another interactive terminal.
use super::*;

pub(crate) struct TerminalThumbnail {
    shell: WeakEntity<Shell>,
    display: frame::Display,
}

impl TerminalThumbnail {
    pub(crate) fn new(shell: &Entity<Shell>, cx: &mut Context<Self>) -> Self {
        cx.observe(shell, |view, _, cx| {
            view.display.invalidate();
            cx.notify();
        })
        .detach();
        Self {
            shell: shell.downgrade(),
            display: frame::Display::default(),
        }
    }
}

impl Render for TerminalThumbnail {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let session = shell.read(cx);
        // A keyboard shortcut can activate the tab under a stationary pointer.
        if session.locked()
            || session.owner.upgrade().is_none_or(|owner| {
                let w = owner.read(cx);
                w.groups.values().any(|g| {
                    w.files.get(&g.active).and_then(|slot| slot.shell.as_ref()) == Some(&shell)
                })
            })
        {
            self.display.invalidate();
            return div().into_any_element();
        }
        let rem = win.rem_size();
        session
            .preview_screen(&mut self.display, size(rem * 20., rem * 12.), win, cx)
            .id("terminal-thumbnail")
            .test_support()
            .mt_1()
            .into_any_element()
    }
}

impl Shell {
    /// Scale the existing grid without resizing the PTY or mounting a second
    /// interactive shell. The canvas is absolute, so size its clipping parent.
    fn preview_screen(
        &self,
        display: &mut frame::Display,
        available: Size<Pixels>,
        win: &Window,
        cx: &App,
    ) -> Div {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let appearance = &self.appearance;
        let (size, height) = appearance.metrics();
        let rem = win.rem_size();
        let size = size.to_pixels(rem);
        let system = win.text_system();
        let advance = system
            .ch_advance(system.resolve_font(&appearance.font()), size)
            .unwrap_or(size * 0.63)
            * (f32::from(appearance.options.character_spacing) / 100.);
        let width = advance.max(px(1.)) * f32::from(cols.max(1));
        let height = height.to_pixels(rem) * f32::from(rows.max(1));
        let scale = (available.width.max(px(1.)) / width)
            .min(available.height.max(px(1.)) / height)
            .min(1.);
        display.fit_thumbnail(scale);
        let palette = appearance.palette(self.scheme, cx);
        display
            .view(
                screen,
                frame::CursorState::for_terminal(self.closed, false),
                &palette,
                self.pointer.selected,
                appearance,
                win,
            )
            .relative()
            .w((width * scale).ceil())
            .h((height * scale).ceil())
            .bg(rgb(palette.plain().background()))
    }

    pub(crate) fn drag_preview(shell: Entity<Shell>) -> impl IntoElement {
        container_query(move |available, win, cx| {
            let shell = shell.read(cx);
            if shell.locked() {
                let locked = label("terminal.lock.locked");
                return div()
                    .id("terminal-drag-locked")
                    .test_support()
                    .aria_label(locked.clone())
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(locked)
                    .into_any_element();
            }
            shell
                .preview_screen(&mut frame::Display::default(), available, win, cx)
                .size_full()
                .into_any_element()
        })
        .size_full()
    }
}
