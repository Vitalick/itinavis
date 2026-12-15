use super::{Map, Source, State, Web, sibling};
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
async fn discovers_web_maps_without_selecting_a_source_or_changing_modes(cx: &mut TestAppContext) {
    let (window, pane) = viewer(cx).await;
    let _guard = WEB_PREVIEW.lock().unwrap();
    for (name, body, map, mode) in [
        ("main.js", "let n=1;", "main.js.map", Mode::Source),
        ("main.css", "a{color:red}", "main.css.map", Mode::Formatted),
        (
            "main.js",
            "let n=1;\n//# sourceMappingURL=build.map",
            "build.map",
            Mode::Both,
        ),
        (
            "main.css",
            "a{color:red}/*# sourceMappingURL=./style.map */",
            "style.map",
            Mode::Source,
        ),
    ] {
        let files = Arc::new(Files::default());
        let asset = format!("/dist/{name}");
        let adjacent = format!("/dist/{map}");
        files.put(&asset, body);
        files.put(&adjacent, MAP);
        pane.update(cx, |p, cx| {
            for rule in &mut p.rules.formats {
                rule.mode = mode;
            }
            p.show(Some(files.file(&asset)), cx);
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("web-sources").visible());
            let p = pane.read(cx);
            assert_eq!(p.text.mode, mode);
            assert_eq!(p.text.web.selected, None);
            let Map::Ready(sources) = &p.text.web.map else {
                panic!("expected {adjacent}");
            };
            assert_eq!(sources[0].name, "../src/app.ts");
            assert_eq!(sources[0].text, "let n: number = 1;");
        })
        .unwrap();
        assert_eq!(*files.probes.lock().unwrap(), [PathBuf::from(&adjacent)]);
        assert_eq!(
            *files.reads.lock().unwrap(),
            [PathBuf::from(asset), PathBuf::from(adjacent)]
        );
    }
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
        assert!(matches!(state.map, Map::Ready(_)));
        assert_eq!(state.selected, Some(0));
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
    cx.update(|cx| assert!(matches!(pane.read(cx).text.web.map, Map::Ready(_))));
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
    cx.update(|cx| assert!(matches!(pane.read(cx).text.web.map, Map::Ready(_))));
    assert_eq!(
        *files.reads.lock().unwrap(),
        [
            PathBuf::from("/dist/app.css"),
            PathBuf::from("/dist/app.css.map")
        ]
    );
}

#[test]
fn extending_source_keeps_the_selected_member_only_for_the_same_map() {
    let path = Path::new("x.js");
    let mut state = State {
        map: Map::Ready(Arc::new(vec![Source {
            name: "test.ts".into(),
            text: "let a".into(),
        }])),
        loaded_name: sibling(path),
        selected: Some(0),
        ..Default::default()
    };
    let mut next = state.reload();
    let mut web = Web {
        language: "javascript",
        formatted: Ok(String::new()),
        map_name: None,
    };
    next.reconcile(path, &web);
    assert_eq!(next.selected, Some(0));
    assert!(matches!(next.map, Map::Ready(_)));
    web.map_name = Some("original.map".into());
    next.reconcile(path, &web);
    assert_eq!(next.selected, None);
    assert!(matches!(next.map, Map::Idle));
}

#[gpui_kit::test]
async fn reading_the_tail_rechecks_the_map_only_if_the_name_changes(cx: &mut TestAppContext) {
    let (window, pane) = viewer(cx).await;
    let _guard = WEB_PREVIEW.lock().unwrap();
    for (directive, expected) in [
        ("", vec!["/dist/bundle.js.map"]),
        (
            "\n//# sourceMappingURL=full.map",
            vec!["/dist/bundle.js.map", "/dist/full.map"],
        ),
    ] {
        let files = Arc::new(Files::default());
        let prefix = "// bundle\n".repeat(itinavis_viewer::PREVIEW_LIMIT / 10 + 1);
        files.put("/dist/bundle.js", format!("{prefix}let n=1;{directive}"));
        for path in &expected {
            files.put(path, MAP);
        }
        pane.update(cx, |p, cx| p.show(Some(files.file("/dist/bundle.js")), cx));
        cx.run_until_parked();
        cx.update(|cx| assert!(matches!(pane.read(cx).text.web.map, Map::Ready(_))));
        click(window, "text-load", cx);
        cx.update(|cx| {
            let state = &pane.read(cx).text.web;
            assert!(matches!(state.map, Map::Ready(_)));
            assert_eq!(state.selected, None);
        });
        assert_eq!(
            *files.probes.lock().unwrap(),
            expected.into_iter().map(PathBuf::from).collect::<Vec<_>>()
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
fn a_missing_declared_map_falls_back_but_consent_never_moves_to_another_file() {
    let files = Arc::new(Files::default());
    files.put("/dist/app.js.map", MAP);
    let file = files.file("/dist/app.js");
    let check =
        |approved| super::load(&file, Some("declared.map"), 32, approved, &|| true).unwrap();
    let Map::Confirm(fallback) = check(None) else {
        panic!("missing confirmation for the default sibling");
    };
    assert_eq!(fallback, "app.js.map");
    files.put("/dist/declared.map", MAP);
    assert!(matches!(check(Some(&fallback)), Map::Confirm(name) if name == "declared.map"));
    assert!(files.reads.lock().unwrap().is_empty());
}
