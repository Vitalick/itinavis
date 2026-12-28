use super::*;

fn suggested_name(data: &Catalog, profile: &Profile) -> String {
    let names = data
        .profiles
        .iter()
        .filter(|p| p.group == profile.group)
        .map(|p| p.name.to_lowercase())
        .collect::<BTreeSet<_>>();
    for suffix in 1.. {
        let name = format!("{} ({suffix})", profile.name);
        if !names.contains(&name.to_lowercase()) {
            return name;
        }
    }
    unreachable!()
}

#[derive(Clone)]
struct Duplicate {
    source: Profile,
    name: Field,
    address: Field,
    port: Field,
}

impl Duplicate {
    fn save(
        &self,
        m: &mut Manager,
        win: &mut Window,
        cx: &mut Context<Manager>,
    ) -> Result<(), &'static str> {
        let store = m.store.read(cx);
        if store.busy
            || store.path.is_none()
            || store.data.profile(self.source.id) != Some(&self.source)
        {
            return Err("ssh.profile.conflict");
        }
        let mut next = store.data.clone();
        let mut copy = self.source.clone();
        let id = next.new_id();
        copy.id = id;
        copy.name = text(&self.name, cx);
        copy.prefs.last_identity = None;
        let address = text(&self.address, cx);
        match &mut copy.storage {
            None => {
                copy.host = address;
                copy.port = text(&self.port, cx)
                    .parse()
                    .map_err(|_| "ssh.profile.invalid_port")?;
            }
            Some(Storage::Web { url, .. } | Storage::Ftp { url, .. }) => *url = address,
            Some(Storage::S3 { settings, .. }) => settings.endpoint = address,
            Some(Storage::Rclone { remote, .. }) => *remote = address,
            Some(Storage::Unavailable(_)) => return Err("plugins.unavailable"),
        }
        next.save_profile(copy)?;
        m.persist(next, Some(id), win, cx);
        Ok(())
    }
}

impl Manager {
    pub(super) fn duplicate_profile(&mut self, id: u64, win: &mut Window, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        let Some(profile) = s.data.profile(id).filter(|_| !s.busy && s.path.is_some()) else {
            return;
        };
        let (address_key, address) = match &profile.storage {
            None => ("server.find.host", &profile.host),
            Some(Storage::Web { url, .. } | Storage::Ftp { url, .. }) => ("server.find.host", url),
            Some(Storage::S3 { settings, .. }) => ("s3.endpoint", &settings.endpoint),
            Some(Storage::Rclone { remote, .. }) => ("rclone.remote", remote),
            Some(Storage::Unavailable(_)) => return,
        };
        let name = suggested_name(&s.data, profile);
        let port = profile.port.to_string();
        let address = address.clone();
        let source = profile.clone();
        let form = Duplicate {
            source,
            name: rename::selected_input(name, win, cx),
            address: cx.new(|cx| InputState::new(win, cx).default_value(address)),
            port: cx.new(|cx| InputState::new(win, cx).default_value(port)),
        };
        let focus = form.name.clone();
        win.on_next_frame(move |win, cx| {
            focus.update(cx, |field, cx| {
                field.focus(win, cx);
                field.select_all(win, cx);
            })
        });
        let owner = cx.weak_entity();
        let error = cx.new(|_| None::<&'static str>);
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let owner = owner.clone();
            let form = form.clone();
            let error = error.clone();
            let row = |id: &'static str, key: &'static str, field: &Field| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label(key))
                    .child(Input::new(field).id(id).aria_label(label(key)))
            };
            dialog
                .confirm()
                .title(label("server.actions.duplicate"))
                .footer(buttons("server.edit.copy"))
                .child(row("duplicate-name", "ssh.profile.name", &form.name))
                .child(row("duplicate-address", address_key, &form.address))
                .when(form.source.storage.is_none(), |dialog| {
                    dialog.child(row("duplicate-port", "ssh.port", &form.port))
                })
                .when_some(*error.read(cx), |d, key| {
                    d.child(div().text_color(cx.theme().danger).child(label(key)))
                })
                .on_ok(move |_, win, cx| {
                    if let Ok(Err(key)) = owner.update(cx, |m, cx| form.save(m, win, cx)) {
                        error.update(cx, |v, _| *v = Some(key));
                        win.refresh();
                        return false;
                    }
                    true
                })
        });
    }
}
