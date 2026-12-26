//! A tooltip observes the parser without mounting another interactive terminal.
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
        let shell = shell.read(cx);
        if shell.locked() {
            self.display.invalidate();
            return div().into_any_element();
        }
        let screen = shell.parser.screen();
        let (rows, cols) = screen.size();
        let appearance = &shell.appearance;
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
        let scale = (rem * 20. / width).min(rem * 12. / height).min(1.);
        self.display.fit_thumbnail(scale);
        let palette = appearance.palette(shell.scheme, cx);
        div()
            .id("terminal-thumbnail")
            .test_support()
            .relative()
            .mt_1()
            .w((width * scale).ceil())
            .h((height * scale).ceil())
            .bg(rgb(palette.plain().background()))
            .overflow_hidden()
            .child(self.display.view(
                screen,
                frame::CursorState::for_terminal(shell.closed, false),
                &palette,
                shell.pointer.selected,
                appearance,
                win,
            ))
            .into_any_element()
    }
}
