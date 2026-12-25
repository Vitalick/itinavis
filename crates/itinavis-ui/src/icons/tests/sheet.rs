//! Compare optical sizes in actual D3D11 output, including atlas sampling.
use super::*;
use gpui_kit::{
    Bounds, ParentElement, Styled, WindowBounds, WindowOptions, application, div, point, rgb, svg,
};

struct Sheet;

impl Render for Sheet {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use_window_scale(win, cx);
        let mut paths = Icons.list("icons/").unwrap();
        paths.sort();
        paths.retain(|p| {
            let name = p.trim_start_matches("icons/").trim_end_matches(".svg");
            small::path(name).is_some()
                || matches!(
                    name,
                    "github"
                        | "keyboard"
                        | "square-terminal"
                        | "square-play"
                        | "folder-open"
                        | "rows-2"
                        | "terminal"
                )
        });
        let mut root = div().size_full().bg(rgb(0xf8f9fb)).child(
            div()
                .absolute()
                .top(px(360.))
                .w_full()
                .h(px(360.))
                .bg(rgb(0x23252b)),
        );
        assert!(paths.len() <= 16 * 11);
        for (i, path) in paths.into_iter().enumerate() {
            let path = gpui_kit::component::resolve_icon_path(path, cx);
            let col = i % 16;
            let row = i / 16;
            for (j, side) in [12, 14, 16].into_iter().enumerate() {
                let x = col * 80 + j * 22 + (36 - side) / 2;
                for k in 0..2 {
                    let y = k * 360 + row * 32 + (40 - side) / 2;
                    root = root.child(
                        svg()
                            .path(path.clone())
                            .absolute()
                            .left(px(x as f32))
                            .top(px(y as f32))
                            .size(px(side as f32))
                            .text_color(rgb(if k == 0 { 0x23252b } else { 0xf2f5ff })),
                    );
                }
            }
        }
        root
    }
}

#[test]
#[ignore = "Run alone on Windows with D3D11"]
fn icon_sheet() {
    let (tx, rx) = std::sync::mpsc::channel();
    application().with_assets(Icons).run(move |cx| {
        gpui_kit::init(cx);
        init(cx);
        let options = WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1280.), px(720.)),
            ))),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Sheet));
        cx.spawn(async move |cx| {
            let (window, _) = opened.await.unwrap();
            cx.update_window(window, |_, win, cx| {
                win.set_scale_factor(1.);
                win.render_frame(cx);
                win.render_frame(cx);
                let image = win.render_to_image().unwrap();
                image::imageops::crop_imm(&image, 0, 0, 1280, 720)
                    .to_image()
                    .save(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../../target/debug/icons-hd.png"
                    ))
                    .unwrap();
            })
            .unwrap();
            tx.send(()).unwrap();
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    rx.try_recv().unwrap();
}
