use super::*;
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_ui_components::DropdownMenu;

#[derive(Clone, Copy)]
struct Preset {
    name: &'static str,
    endpoint: &'static str,
    region: &'static str,
    path_style: bool,
}

const PRESETS: &[Preset] = &[
    Preset {
        name: "AWS S3",
        endpoint: "",
        region: "us-east-1",
        path_style: false,
    },
    Preset {
        name: "MinIO",
        endpoint: "http://127.0.0.1:9000",
        region: "us-east-1",
        path_style: true,
    },
    Preset {
        name: "Yandex Object Storage",
        endpoint: "https://storage.yandexcloud.net",
        region: "ru-central1",
        path_style: true,
    },
    Preset {
        name: "DigitalOcean Spaces",
        endpoint: "https://nyc3.digitaloceanspaces.com",
        region: "us-east-1",
        path_style: false,
    },
    Preset {
        name: "Linode Object Storage",
        endpoint: "https://us-east-1.linodeobjects.com",
        region: "us-east-1",
        path_style: false,
    },
    Preset {
        name: "Cloudflare R2",
        endpoint: "r2.cloudflarestorage.com",
        region: "auto",
        path_style: true,
    },
];

impl Preset {
    fn endpoint_for(&self, account: &str) -> Option<String> {
        if self.region != "auto" {
            return Some(self.endpoint.to_owned());
        }
        let id = account.trim();
        (id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()))
            .then(|| format!("https://{}.{}", id.to_ascii_lowercase(), self.endpoint))
    }
}

impl Manager {
    pub(super) fn preset_picker(&self, busy: bool, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        Button::new("s3.preset")
            .xsmall()
            .label(label("s3.preset"))
            .dropdown_caret(true)
            .disabled(busy || self.storage.testing)
            .dropdown_menu(move |mut menu, _, _| {
                for &preset in PRESETS {
                    let owner = owner.clone();
                    menu =
                        menu.item(PopupMenuItem::new(preset.name).on_click(move |_, win, cx| {
                            let _ = owner.update(cx, |m, cx| m.choose_preset(preset, win, cx));
                        }));
                }
                menu
            })
    }

    fn choose_preset(&mut self, preset: Preset, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(endpoint) = preset.endpoint_for("") {
            self.apply_preset(preset, endpoint, win, cx);
            return;
        }
        let owner = cx.weak_entity();
        let account = cx.new(|cx| InputState::new(win, cx).placeholder(label("s3.r2_invalid")));
        let focus = account.clone();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let input = account.clone();
            let owner = owner.clone();
            dialog
                .confirm()
                .title(label("s3.r2_account"))
                .footer(commands::buttons("common.apply"))
                .child(
                    Input::new(&account)
                        .id("r2_account")
                        .aria_label(label("s3.r2_account")),
                )
                .child(label("s3.r2_invalid"))
                .on_ok(move |_, win, cx| {
                    let Some(endpoint) = preset.endpoint_for(&input.read(cx).value()) else {
                        return false;
                    };
                    let _ = owner.update(cx, |m, cx| m.apply_preset(preset, endpoint, win, cx));
                    true
                })
        });
        win.on_next_frame(move |win, cx| focus.update(cx, |f, cx| f.focus(win, cx)));
    }

    fn apply_preset(
        &mut self,
        preset: Preset,
        endpoint: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if value(&self.storage.kind, cx) != "storage.s3" {
            return;
        }
        let form = &mut self.storage;
        form.reset_test();
        // Keep keys from the previous provider out of the next signed request.
        if endpoint != text(&form.endpoint, cx) {
            for field in [&form.access, &form.secret, &form.token, &form.profile] {
                field.update(cx, |f, cx| f.set_value("", win, cx));
            }
            let auth = if endpoint.is_empty() {
                "s3.credentials.env"
            } else {
                "s3.credentials.manual"
            };
            form.auth
                .update(cx, |f, cx| f.set_selected_value(&auth, win, cx));
            form.read_only = true;
        }
        form.path_style = preset.path_style;
        form.endpoint
            .update(cx, |f, cx| f.set_value(endpoint, win, cx));
        form.region
            .update(cx, |f, cx| f.set_value(preset.region, win, cx));
        self.error = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{PRESETS, S3Profile};
    #[test]
    fn every_provider_has_a_valid_editable_s3_address() {
        for preset in PRESETS {
            let profile = S3Profile {
                endpoint: preset
                    .endpoint_for("0123456789abcdef0123456789abcdef")
                    .unwrap(),
                region: preset.region.into(),
                bucket: "bucket".into(),
                path_style: preset.path_style,
                ..Default::default()
            };
            profile.validate().unwrap();
        }
        let r2 = PRESETS.iter().find(|p| p.region == "auto").unwrap();
        assert!(r2.endpoint_for("user@remote/path").is_none());
    }
}
