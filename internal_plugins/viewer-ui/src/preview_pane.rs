//! The preview pane renders a document, its source, or a request to download it.
use super::*;

impl PreviewPane {
    fn render_media_preview(
        &self,
        picture: &Picture,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom_label = if self.show_actual_size {
            label("viewer.fit")
        } else {
            "100%".to_owned()
        };
        let mut controls = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().flex_1().min_w_0().truncate().child(self.name.clone()));
        if let Some(doc) = &picture.document {
            controls = controls
                .child(
                    Button::new("preview-page-back")
                        .small()
                        .ghost()
                        .label("‹")
                        .accessibility_label(label("viewer.page_back"))
                        .tooltip(label("viewer.page_back"))
                        .disabled(doc.index == 0)
                        .on_click(cx.listener(|p, _, _, cx| p.turn(-1, cx))),
                )
                .child(div().text_xs().whitespace_nowrap().child(format!(
                    "{} / {}",
                    doc.index + 1,
                    doc.count
                )))
                .child(
                    Button::new("preview-page-next")
                        .small()
                        .ghost()
                        .label("›")
                        .accessibility_label(label("viewer.page_next"))
                        .tooltip(label("viewer.page_next"))
                        .disabled(doc.index + 1 == doc.count)
                        .on_click(cx.listener(|p, _, _, cx| p.turn(1, cx))),
                );
        } else {
            if let Some(format) = picture.format {
                let kind = format!("{format:?}").to_ascii_uppercase();
                let mut detail = div().text_xs().whitespace_nowrap();
                if let Some(ext) = media::mismatched_extension(format, &self.name) {
                    detail = detail.text_color(cx.theme().warning).child(
                        label("viewer.image_format_mismatch")
                            .replace("{format}", &kind)
                            .replace("{ext}", ext),
                    );
                } else {
                    detail = detail.text_color(cx.theme().muted_foreground).child(kind);
                }
                controls = controls.child(detail);
            }
            controls = controls.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{} × {}", picture.width, picture.height)),
            );
        }
        controls = controls.child(
            Button::new("preview-scale")
                .small()
                .label(zoom_label)
                .on_click(cx.listener(|pane, _, _, cx| {
                    pane.show_actual_size = !pane.show_actual_size;
                    pane.scroll = ScrollHandle::new();
                    cx.notify();
                })),
        );
        if picture.xml.is_some() {
            controls = controls.child(Button::new("svg-xml").small().label("XML").on_click(
                cx.listener(|pane, _, _, cx| {
                    if pane.show_xml() {
                        pane.remember_mode(Some(Mode::Source), cx);
                        cx.emit(EditabilityChanged);
                        cx.notify();
                    }
                }),
            ));
        }
        if picture.transparent {
            controls = controls.flex_wrap().child(self.background_controls(cx));
        }
        let image = img(picture.image.clone()).object_fit(ObjectFit::Contain);
        let canvas = div()
            .id("preview-image")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .bg(cx.theme().muted);
        let backdrop = || picture.transparent.then(|| self.background.paint());
        let canvas = if self.show_actual_size {
            // SVG dimensions are CSS pixels. Raster files use physical pixels.
            let scale = if picture.xml.is_some() {
                1.
            } else {
                window.scale_factor()
            };
            canvas.track_scroll(&self.scroll).overflow_scroll().child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .children(backdrop())
                    .child(image.size_full())
                    .w(px(picture.width as f32 / scale))
                    .h(px(picture.height as f32 / scale)),
            )
        } else {
            canvas
                .overflow_hidden()
                .children(backdrop())
                .child(image.size_full())
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_sm()
            .bg(cx.theme().background)
            .child(controls)
            .child(canvas)
            .into_any_element()
    }
}

impl Render for PreviewPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(&self.content,Content::Picture(p) if p.transparent) {
            self.prepare_picker(window, cx);
        }
        if self.svg_picture.is_some() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div().p_1().child(
                        Button::new("svg-image")
                            .small()
                            .label(label("viewer.background.image"))
                            .on_click(cx.listener(|pane, _, _, cx| {
                                pane.remember_mode(Some(Mode::Formatted), cx);
                                if let Some(picture) = pane.svg_picture.take() {
                                    pane.content = Content::Picture(picture);
                                    pane.text = Default::default();
                                    cx.emit(EditabilityChanged);
                                    cx.notify();
                                }
                            })),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.render_text_preview(window, cx)),
                )
                .into_any_element();
        }
        let (summary, body) = match &self.content {
            Content::Picture(picture) => return self.render_media_preview(picture, window, cx),
            Content::Ready {
                format: Format::Text | Format::Syntax(_),
                ..
            } => return self.render_text_preview(window, cx),
            Content::Request(_) => {
                return div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_3()
                    .text_sm()
                    .child(div().truncate().child(self.name.clone()))
                    .child(
                        label("viewer.media.remote").replace(
                            "{limit}",
                            &self
                                .rules
                                .size_units
                                .format(u64::from(self.rules.download_mib.clamp(1, 256)) << 20),
                        ),
                    )
                    .when_some(self.size, |d, size| {
                        d.child(format!(
                            "{} · {size} {}",
                            self.rules.size_units.format(size),
                            label("units.byte")
                        ))
                    })
                    .child(
                        Button::new("preview-download")
                            .label(label("viewer.media.load"))
                            .on_click(cx.listener(|pane, _, _, cx| {
                                if let Content::Request(request) = &pane.content {
                                    pane.download_approved = true;
                                    pane.read(
                                        request.file.clone(),
                                        request.plugin.clone(),
                                        request.mode,
                                        ReadAccess::Explicit,
                                        cx,
                                    );
                                }
                            })),
                    )
                    .child(
                        Button::new("preview-cancel")
                            .label(label("common.cancel"))
                            .on_click(cx.listener(|pane, _, _, cx| {
                                pane.discard(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element();
            }
            Content::Idle => (String::new(), label("viewer.pick").into()),
            Content::Loading => (String::new(), label("status.loading").into()),
            Content::Error(e) => (label("status.failed"), e.clone()),
            Content::Ready {
                format,
                body,
                truncated,
                fallback,
                ..
            } => {
                let mut summary = match format {
                    Format::Text | Format::Syntax(_) => label("viewer.text"),
                    Format::Hex => label("viewer.hex"),
                    Format::Custom(name) => name.clone(),
                };
                if *fallback {
                    summary.push_str(" · ");
                    summary.push_str(&label("viewer.fallback"));
                }
                if *truncated {
                    summary.push_str(" · ");
                    summary.push_str(&label("viewer.limit"));
                }
                let body = if body.is_empty() {
                    label("viewer.empty").into()
                } else {
                    body.clone()
                };
                (summary, body)
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_sm()
            .bg(cx.theme().background)
            .child(
                div()
                    .h(px(42.))
                    .flex_shrink_0()
                    .px_3()
                    .gap_2()
                    .flex()
                    .items_center()
                    .child(Icon::new(IconName::Eye).small().text_color(cx.theme().link))
                    .child(div().flex_1().min_w_0().truncate().child(self.name.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary),
                    ),
            )
            .child(
                div()
                    .id("preview-body")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .p_3()
                    .font_family("monospace")
                    .whitespace_nowrap()
                    .child(body),
            )
            .into_any_element()
    }
}
