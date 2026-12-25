//! Exercise the real DirectWrite shaper and the terminal's D3D11 canvas.
use crate::terminal::{
    Appearance, Scheme,
    frame::{CursorState, Display, Faces, align_to_grid, cell_columns, symbols::Row},
};
use gpui_kit::{
    AppContext, Context, IntoElement, ParentElement, Render, Styled, TextRun, Window,
    WindowOptions, application, assets, div, px, rgb, size, test::TestWindowExt,
};

struct Sample;

impl Render for Sample {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut parser = vt100::Parser::new(1, 50, 0);
        parser.process("AB  A🙂B  A👩‍💻B  →        master".as_bytes());
        let palette = Scheme::Dark.palette(0, 0, true);
        let mut sample = div()
            .size_full()
            .p_3()
            .bg(rgb(palette.plain().background()));
        for pixels in [12, 20, 32] {
            for smooth in [true, false] {
                let mut appearance = Appearance::default();
                appearance.size = appearance.size.with_application(pixels);
                appearance.options.smooth = smooth;
                let line = Display::default().view(
                    parser.screen(),
                    CursorState::Active,
                    &palette,
                    None,
                    &appearance,
                    win,
                );
                sample = sample.child(line.relative().w_full().h(px(f32::from(pixels) * 1.6)));
            }
        }
        sample
    }
}

fn check_columns(win: &Window) {
    for size in [12., 20., 32.].map(px) {
        let faces = Faces::new(Appearance::default().font(), size, win);
        for text in ["AB", "AB", "A→B", "A🙂B", "A👩‍💻B"] {
            let mut parser = vt100::Parser::new(1, 16, 0);
            parser.process(text.as_bytes());
            let columns = cell_columns(parser.screen(), 0, text);
            let mut row = Row::default();
            row.reset(text);
            row.push(
                TextRun {
                    len: text.len(),
                    font: faces.font.clone(),
                    ..Default::default()
                },
                &columns,
                &faces,
                win,
            );
            let mut line = row.shape(size, win);
            align_to_grid(&mut line, &columns, faces.width);
            let glyphs: Vec<_> = line.runs.iter().flat_map(|run| &run.glyphs).collect();
            assert!(glyphs.iter().all(|g| g.id.0 != 0), "{text}: {glyphs:?}");
            assert!(glyphs.iter().any(|g| g.index == 1), "{text}: {glyphs:?}");
            let last = glyphs.last().unwrap();
            assert_eq!(last.index, text.len() - 1);
            let col = parser.screen().cursor_position().1 - 1;
            assert!((last.position.x - faces.width * f32::from(col)).abs() < px(0.01));
            assert_eq!(parser.screen().contents(), text);
        }
    }
}

#[test]
#[ignore = "Run alone with DirectWrite and D3D11 on Windows"]
fn windows_terminal_symbol_grid() {
    let (send, receive) = std::sync::mpsc::channel();
    application().with_assets(assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        let options = WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Sample));
        cx.spawn(async move |cx| {
            let (window, _) = opened.await.unwrap();
            cx.update_window(window, |_, win, _| win.resize(size(px(820.), px(270.))))
                .unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                check_columns(win);
                let image = win.render_to_image().unwrap();
                image
                    .save(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../../target/debug/terminal-symbols.png"),
                    )
                    .unwrap();
                win.remove_window();
            })
            .unwrap();
            send.send(()).unwrap();
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    receive.try_recv().unwrap();
}
