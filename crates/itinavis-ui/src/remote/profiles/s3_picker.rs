//! Optional account queries. Merely opening the connection editor never reads
//! credentials or sends a request. Manual bucket and region input remains valid.
use super::*;
use gpui_kit::component::command::{CommandItem, CommandState};
use itinavis_storage::{BucketBrowser, Credentials, S3Profile};
use std::io;

mod presets;
#[cfg(test)]
mod tests;

// https://docs.aws.amazon.com/general/latest/gr/s3.html
const REGIONS: &[&str] = &[
    "us-east-1",
    "us-east-2",
    "us-west-1",
    "us-west-2",
    "af-south-1",
    "ap-east-1",
    "ap-east-2",
    "ap-northeast-1",
    "ap-northeast-2",
    "ap-northeast-3",
    "ap-south-1",
    "ap-south-2",
    "ap-southeast-1",
    "ap-southeast-2",
    "ap-southeast-3",
    "ap-southeast-4",
    "ap-southeast-5",
    "ap-southeast-6",
    "ap-southeast-7",
    "ca-central-1",
    "ca-west-1",
    "cn-north-1",
    "cn-northwest-1",
    "eu-central-1",
    "eu-central-2",
    "eu-north-1",
    "eu-south-1",
    "eu-south-2",
    "eu-west-1",
    "eu-west-2",
    "eu-west-3",
    "il-central-1",
    "me-central-1",
    "me-south-1",
    "mx-central-1",
    "sa-east-1",
    "us-gov-east-1",
    "us-gov-west-1",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    Bucket,
    Region,
    Profile,
}

impl FieldKind {
    fn title(self) -> &'static str {
        match self {
            Self::Bucket => "s3.buckets_list.buckets",
            Self::Region => "s3.buckets_list.regions",
            Self::Profile => "s3.buckets_list.profiles",
        }
    }
}

struct Account {
    settings: S3Profile,
    credentials: Option<Credentials>,
    auth: &'static str,
}

struct S3Picker {
    owner: WeakEntity<Manager>,
    generation: u64,
    command: Entity<CommandState>,
    kind: FieldKind,
    current: String,
    account: Option<Account>,
    client: Option<BucketBrowser>,
    entries: Vec<(String, Option<String>)>,
    next: Option<String>,
    seen: BTreeSet<String>,
    error: Option<String>,
    loading: bool,
}

impl Manager {
    pub(super) fn s3_choices(&self, busy: bool, cx: &Context<Self>) -> impl IntoElement {
        let public = value(&self.storage.auth, cx) == "s3.credentials.public";
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(self.preset_picker(busy, cx))
            .children(
                [FieldKind::Bucket, FieldKind::Region, FieldKind::Profile]
                    .into_iter()
                    .map(|kind| {
                        Button::new(kind.title())
                            .xsmall()
                            .label(label(kind.title()))
                            .disabled(
                                busy || self.storage.testing || kind == FieldKind::Bucket && public,
                            )
                            .on_click(
                                cx.listener(move |m, _, win, cx| m.open_s3_picker(kind, win, cx)),
                            )
                    }),
            )
    }

    fn open_s3_picker(&mut self, kind: FieldKind, win: &mut Window, cx: &mut Context<Self>) {
        if !enabled(Plugin::S3) {
            self.error = Some("plugins.unavailable");
            cx.notify();
            return;
        }
        let account = if kind == FieldKind::Bucket {
            let Some(Storage::S3 { settings, .. }) = self.storage.settings(cx) else {
                return;
            };
            if settings.validate_account().is_err() {
                self.error = Some("s3.invalid");
                cx.notify();
                return;
            }
            if !self.valid_access(cx) {
                self.error = Some("vault.changed");
                cx.notify();
                return;
            }
            let credentials = match self.storage.credentials(cx) {
                Ok(Some(Login::S3(c))) => Some(c),
                Ok(None) if !settings.anonymous => None,
                _ => {
                    self.error = Some("s3.credentials.keys_needed");
                    cx.notify();
                    return;
                }
            };
            Some(Account {
                settings,
                credentials,
                auth: value(&self.storage.auth, cx),
            })
        } else {
            None
        };
        self.error = None;
        let current = text(
            match kind {
                FieldKind::Bucket => &self.storage.bucket,
                FieldKind::Region => &self.storage.region,
                FieldKind::Profile => &self.storage.profile,
            },
            cx,
        );
        let owner = cx.weak_entity();
        let command = cx.new(|cx| CommandState::new(win, cx));
        let focus = command.clone();
        let list = cx.new(|cx| {
            let mut list = S3Picker {
                owner,
                generation: self.storage.generation,
                command,
                kind,
                current,
                account,
                client: None,
                entries: vec![],
                next: None,
                seen: BTreeSet::new(),
                error: None,
                loading: false,
            };
            if list
                .account
                .as_ref()
                .is_none_or(|a| a.settings.endpoint.is_empty())
            {
                list.load(cx);
            }
            list
        });
        win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .title(label(kind.title()))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 34.))
                .child(list.clone())
        });
        win.on_next_frame(move |win, cx| focus.update(cx, |field, cx| field.focus(win, cx)));
    }

    fn apply_s3_choice(
        &mut self,
        kind: FieldKind,
        (name, region): (String, Option<String>),
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = &mut self.storage;
        form.reset_test();
        match kind {
            FieldKind::Bucket => {
                form.bucket.update(cx, |f, cx| f.set_value(name, win, cx));
                if let Some(region) = region.filter(|s| !s.is_empty()) {
                    form.region.update(cx, |f, cx| f.set_value(region, win, cx));
                }
            }
            FieldKind::Region => form.region.update(cx, |f, cx| f.set_value(name, win, cx)),
            FieldKind::Profile => {
                form.auth.update(cx, |f, cx| {
                    f.set_selected_value(&"s3.credentials.profile", win, cx)
                });
                form.profile.update(cx, |f, cx| f.set_value(name, win, cx));
            }
        }
        self.error = None;
        cx.notify();
    }
}

impl S3Picker {
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.kind == FieldKind::Region {
            self.entries = REGIONS.iter().map(|s| (s.to_string(), None)).collect();
            return;
        }
        self.error = None;
        self.loading = true;
        let account = self.account.take();
        let client = self.client.clone();
        let cursor = self.next.take();
        let kind = self.kind;
        let work = cx.background_spawn(async move {
            if kind == FieldKind::Profile {
                let rows: Vec<(String, Option<String>)> = Credentials::profile_names()?
                    .into_iter()
                    .map(|s| (s, None))
                    .collect();
                return io::Result::Ok((rows, None, None));
            }
            let api = if let Some(acc) = account {
                acc.settings.bucket_browser(acc.credentials)?
            } else {
                client.ok_or(io::ErrorKind::InvalidInput)?
            };
            let page = api.list(cursor.as_deref())?;
            let rows = page
                .entries
                .into_iter()
                .map(|b| (b.name, b.region))
                .collect();
            Ok((rows, page.next, Some(api)))
        });
        cx.spawn(async move |entity, cx| {
            let result = work.await;
            let _ = entity.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok((rows, next, client)) => {
                        this.entries.extend(rows);
                        this.client = client;
                        if next.as_ref().is_some_and(|s| !this.seen.insert(s.clone())) {
                            this.error = Some(label("versions.loop"));
                        } else {
                            this.next = next;
                        }
                    }
                    Err(e)
                        if kind == FieldKind::Bucket
                            && e.kind() == io::ErrorKind::PermissionDenied =>
                    {
                        this.error = Some(label("s3.buckets_list.list_denied"));
                    }
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for S3Picker {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = cx.weak_entity();
        let manager = self.owner.clone();
        let generation = self.generation;
        let kind = self.kind;
        let empty = if self.loading {
            "status.loading"
        } else if self.entries.is_empty() {
            "s3.buckets_list.empty"
        } else {
            "s3.buckets_list.no_matches"
        };
        let mut view = div().flex().flex_col().gap_2().text_sm();
        if let Some(a) = &self.account {
            let source = if a.settings.profile.is_empty() {
                label(a.auth)
            } else {
                format!("{} · {}", label(a.auth), a.settings.profile)
            };
            return view
                .child(label("s3.buckets_list.confirm_list"))
                .child(a.settings.endpoint.clone())
                .child(source)
                .child(
                    Button::new("s3.buckets_list.load")
                        .primary()
                        .label(label("s3.buckets_list.load"))
                        .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                );
        }
        if self.error.is_none() || !self.entries.is_empty() {
            view = view.child(
                crate::controls::filter_command(&self.command)
                    .placeholder(label("s3.buckets_list.match"))
                    .max_h(win.viewport_size().height * 0.4)
                    .items(self.entries.iter().map(|(name, region)| {
                        let text = match region {
                            Some(r) if !r.is_empty() => format!("{name} · {r}"),
                            _ => name.clone(),
                        };
                        CommandItem::new()
                            .label(text)
                            .checked(name == &self.current)
                    }))
                    .empty(move |_, _, _| div().p_3().text_sm().child(label(empty)))
                    .on_confirm(move |index, win, cx| {
                        let Some(list) = list.upgrade() else { return };
                        let Some(item) = list.read(cx).entries.get(index.row).cloned() else {
                            return;
                        };
                        let _ = manager.update(cx, |m, cx| {
                            if m.storage.generation == generation
                                && value(&m.storage.kind, cx) == "storage.s3"
                            {
                                m.apply_s3_choice(kind, item, win, cx);
                            }
                        });
                        win.close_dialog(cx);
                    }),
            );
        }
        view.when_some(self.error.clone(), |view, msg| {
            view.child(div().text_color(cx.theme().danger).child(msg))
        })
        .when(self.loading && !self.entries.is_empty(), |v| {
            v.child(label("status.loading"))
        })
        .when(self.next.is_some(), |v| {
            v.child(
                Button::new("s3.buckets_list.load_next")
                    .small()
                    .label(label("s3.buckets_list.load_next"))
                    .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            )
        })
    }
}
