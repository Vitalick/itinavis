use super::{Map, OsStr, sibling};
use crate::{Mode, PreviewPane};
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, TestAppContext, px, size, test::TestWindowExt,
};
use itinavis_files::{Entry, FileSource, Kind, Location};
use std::{
    collections::HashMap,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const MAP: &str =
    r#"{"version":3,"sources":["../src/app.ts"],"sourcesContent":["let n: number = 1;"]}"#;

// Each GPUI test runs its own deterministic executor. Contending for the shared
// decoder slots across executors parks a test until a different OS thread wakes it.
static WEB_PREVIEW: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct Files {
    data: Mutex<HashMap<PathBuf, Vec<u8>>>,
    probes: Mutex<Vec<PathBuf>>,
    reads: Mutex<Vec<PathBuf>>,
}

impl Files {
    fn put(&self, path: &str, data: impl AsRef<[u8]>) {
        self.data
            .lock()
            .unwrap()
            .insert(path.into(), data.as_ref().to_vec());
    }

    fn file(self: &Arc<Self>, path: &str) -> Location {
        Location {
            source: self.clone(),
            path: path.into(),
        }
    }
}

impl FileSource for Files {
    fn is_remote(&self) -> bool {
        true
    }

    fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
        panic!("source map discovery should not enumerate a directory")
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        panic!("use a bounded preview for source maps")
    }

    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        self.probes.lock().unwrap().push(path.into());
        Ok(self
            .data
            .lock()
            .unwrap()
            .get(path)
            .map(|data| Entry::posix(path.into(), Kind::File, Some(data.len() as u64))))
    }

    fn preview(&self, path: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
        self.reads.lock().unwrap().push(path.into());
        let data = self.data.lock().unwrap();
        let bytes = data.get(path).ok_or(io::ErrorKind::NotFound)?;
        Ok(Box::new(Cursor::new(bytes.clone()).take(limit)))
    }
}

async fn viewer(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<PreviewPane>) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, |_, cx| {
                cx.new(|_| PreviewPane::new(Arc::default()))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1100.), px(760.)));
    (window, pane)
}

fn click(window: AnyWindowHandle, button: &'static str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(button).visible());
        win.click(button, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn opens_only_the_exact_asset_map_and_selects_it_automatically(cx: &mut TestAppContext) {
    let (window, pane) = viewer(cx).await;
    let _guard = WEB_PREVIEW.lock().unwrap();
    for (name, body, mode) in [
        ("index.js", "let n=1;", Mode::Source),
        ("index.min.css", "a{color:red}", Mode::Formatted),
        (
            "index.js",
            "let n=1;\n//# sourceMappingURL=index1.js.map",
            Mode::Both,
        ),
        (
            "main.css",
            "a{color:red}/*# sourceMappingURL=./style.map */",
            Mode::Source,
        ),
    ] {
        let files = Arc::new(Files::default());
        let asset = format!("/dist/{name}");
        let adjacent = format!("{asset}.map");
        files.put(&asset, body);
        files.put("/dist/index1.js.map", MAP);
        files.put("/dist/index2.js.map", MAP);
        files.put("/dist/style.map", MAP);
        let map = format!(
            r#"{{"version":3,"sources":["index1.js","src/{name}","index2.js"],"sourcesContent":["wrong","original","wrong"]}}"#
        );
        files.put(&adjacent, &map);
        pane.update(cx, |p, cx| {
            for rule in &mut p.rules.formats {
                rule.mode = mode;
            }
            p.show(Some(files.file(&asset)), cx);
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let p = pane.read(cx);
            assert_eq!(p.text.mode, mode, "must not rewrite the saved preference");
            assert!(p.text.web.show_mapped_source);
            let Map::Ready {
                name: file_name,
                source,
            } = &p.text.web.map
            else {
                panic!("expected {adjacent}");
            };
            assert_eq!(file_name.to_str().unwrap(), format!("{name}.map"));
            assert_eq!(source.text, "original");
            assert!(win.find("web-source").visible());
            assert_eq!(
                p.text
                    .web
                    .editor
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .value()
                    .as_ref(),
                "original"
            );
            if mode != Mode::Both {
                let shown = p.text.web.editor.clone().unwrap();
                pane.update(cx, |p, cx| p.find_text(win, cx));
                assert_eq!(pane.read(cx).text.find.as_ref().unwrap().editor, shown);
            }
        })
        .unwrap();
        click(window, "viewer.document.rich", cx);
        cx.update(|cx| assert!(!pane.read(cx).text.web.show_mapped_source));
        click(window, "web-source", cx);
        cx.update(|cx| assert!(pane.read(cx).text.web.show_mapped_source));
        assert_eq!(*files.probes.lock().unwrap(), [PathBuf::from(&adjacent)]);
        assert_eq!(
            *files.reads.lock().unwrap(),
            [PathBuf::from(asset), PathBuf::from(adjacent)]
        );
    }
}

#[gpui_kit::test]
async fn remembered_raw_display_keeps_an_adjacent_map_available_without_switching(
    cx: &mut TestAppContext,
) {
    let (window, pane) = viewer(cx).await;
    let _guard = WEB_PREVIEW.lock().unwrap();
    let files = Arc::new(Files::default());
    for name in ["one.js", "two.js", "style.css"] {
        files.put(
            &format!("/dist/{name}"),
            if name.ends_with("css") {
                "a{color:red}"
            } else {
                "let n=1;"
            },
        );
        files.put(&format!("/dist/{name}.map"), MAP);
    }
    let open = |cx: &mut TestAppContext, path| {
        pane.update(cx, |p, cx| p.show(Some(files.file(path)), cx));
        cx.run_until_parked();
    };
    open(cx, "/dist/one.js");
    click(window, "viewer.document.raw", cx);
    open(cx, "/dist/style.css");
    cx.update(|cx| assert!(pane.read(cx).text.web.show_mapped_source));
    open(cx, "/dist/two.js");
    cx.update(|cx| {
        let p = pane.read(cx);
        assert_eq!(p.text.mode, Mode::Source);
        assert!(matches!(p.text.web.map, Map::Ready { .. }));
        assert!(!p.text.web.show_mapped_source);
    });
    click(window, "web-source", cx);
    open(cx, "/dist/one.js");
    cx.update(|cx| assert!(pane.read(cx).text.web.show_mapped_source));
}

#[gpui_kit::test]
async fn missing_map_stays_quiet_until_an_explicit_retry(cx: &mut TestAppContext) {
    let (window, pane) = viewer(cx).await;
    let _guard = WEB_PREVIEW.lock().unwrap();
    let files = Arc::new(Files::default());
    pane.update(cx, |p, cx| {
        p.show_draft(
            Some(files.file("/dist/app.js")),
            "app.js".into(),
            "let n=1;".into(),
            cx,
        );
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.render_frame(cx);
        assert!(matches!(pane.read(cx).text.web.map, Map::Idle));
        assert!(win.find("web-map").visible());
    })
    .unwrap();
    assert_eq!(files.probes.lock().unwrap().len(), 1);
    assert!(files.reads.lock().unwrap().is_empty());
    files.put("/dist/app.js.map", MAP);
    click(window, "web-map", cx);
    cx.update(|cx| {
        let state = &pane.read(cx).text.web;
        assert!(matches!(state.map, Map::Ready { .. }));
        assert!(state.show_mapped_source);
    });
    assert_eq!(
        *files.reads.lock().unwrap(),
        [PathBuf::from("/dist/app.js.map")]
    );
}

#[gpui_kit::test]
async fn remote_map_larger_than_threshold_waits_for_its_own_confirmation(cx: &mut TestAppContext) {
    let (window, pane) = viewer(cx).await;
    let _guard = WEB_PREVIEW.lock().unwrap();
    let files = Arc::new(Files::default());
    files.put("/dist/app.css", "a{color:red}");
    let mut bytes = MAP.as_bytes().to_vec();
    bytes.resize(1 << 20, b' ');
    files.put("/dist/app.css.map", &bytes);
    pane.update(cx, |p, cx| {
        p.rules.download_mib = 1;
        p.show(Some(files.file("/dist/app.css")), cx);
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(matches!(pane.read(cx).text.web.map, Map::Ready { .. })));
    bytes.push(b' ');
    files.put("/dist/app.css.map", &bytes);
    files.reads.lock().unwrap().clear();
    pane.update(cx, |p, cx| p.show(Some(files.file("/dist/app.css")), cx));
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(matches!(
            &pane.read(cx).text.web.map,
            Map::Confirm(name) if name == "app.css.map"
        ));
    });
    assert_eq!(
        *files.reads.lock().unwrap(),
        [PathBuf::from("/dist/app.css")]
    );
    click(window, "web-map", cx);
    cx.update(|cx| assert!(matches!(pane.read(cx).text.web.map, Map::Ready { .. })));
    assert_eq!(
        *files.reads.lock().unwrap(),
        [
            PathBuf::from("/dist/app.css"),
            PathBuf::from("/dist/app.css.map")
        ]
    );
}

#[gpui_kit::test]
async fn reading_the_tail_never_fetches_a_second_map(cx: &mut TestAppContext) {
    let (window, pane) = viewer(cx).await;
    let _guard = WEB_PREVIEW.lock().unwrap();
    for directive in ["", "\n//# sourceMappingURL=full.map"] {
        let files = Arc::new(Files::default());
        let prefix = "// bundle\n".repeat(itinavis_viewer::PREVIEW_LIMIT / 10 + 1);
        files.put("/dist/bundle.js", format!("{prefix}let n=1;{directive}"));
        files.put("/dist/bundle.js.map", MAP);
        files.put("/dist/full.map", MAP);
        pane.update(cx, |p, cx| p.show(Some(files.file("/dist/bundle.js")), cx));
        cx.run_until_parked();
        cx.update(|cx| assert!(matches!(pane.read(cx).text.web.map, Map::Ready { .. })));
        let editor = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                pane.read(cx).text.web.editor.as_ref().unwrap().entity_id()
            })
            .unwrap();
        click(window, "text-load", cx);
        cx.update(|cx| {
            let state = &pane.read(cx).text.web;
            assert!(matches!(state.map, Map::Ready { .. }));
            assert!(state.show_mapped_source);
            assert_eq!(state.editor.as_ref().unwrap().entity_id(), editor);
        });
        assert_eq!(
            *files.probes.lock().unwrap(),
            [PathBuf::from("/dist/bundle.js.map")]
        );
    }
}

#[test]
fn only_a_fixed_sibling_can_be_requested() {
    assert_eq!(sibling(Path::new("/x/main.js")).unwrap(), "main.js.map");
    assert_eq!(
        sibling(Path::new("/x/сайт.min.css")).unwrap(),
        "сайт.min.css.map"
    );
}

#[test]
fn the_download_approval_and_lookups_are_bound_to_the_exact_sibling() {
    let files = Arc::new(Files::default());
    files.put("/dist/declared.map", MAP);
    let file = files.file("/dist/app.js");
    let check = |approved| super::load(&file, 32, approved, &|| true).unwrap();
    assert!(matches!(check(None), Map::Idle));
    files.put("/dist/app.js.map", MAP);
    assert!(
        matches!(check(Some(OsStr::new("declared.map"))), Map::Confirm(name) if name == "app.js.map")
    );
    assert!(files.reads.lock().unwrap().is_empty());
    assert!(matches!(
        check(Some(OsStr::new("app.js.map"))),
        Map::Ready { .. }
    ));
    assert_eq!(
        *files.reads.lock().unwrap(),
        [PathBuf::from("/dist/app.js.map")]
    );
}
