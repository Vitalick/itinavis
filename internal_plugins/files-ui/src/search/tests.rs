use super::{BLOCK, Batch, Query, contains, walk};
use crate::{FilePane, PaneOptions};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, TestAppContext, Window, px, size, test::TestWindowExt,
};
use itinavis_analysis::Scan;
use itinavis_files::{Entry, FileSource, Kind, Location};
use std::{
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

#[test]
fn wildcards_alternatives_and_literal_names_respect_case() {
    let matches = |mask, case, name: &str| {
        Query::new([mask, "", "", ""], false, case)
            .unwrap()
            .accepts(&Entry::posix(name.into(), Kind::File, None))
    };
    assert!(matches(" *.log ; отчёт?.txt ", false, "ОТЧЁТя.TXT"));
    assert!(!matches("*.log;отчёт?.txt", true, "ОТЧЁТя.TXT"));
    assert!(!matches("*.log;отчёт?.txt", false, "отчёт11.txt"));
    assert!(matches("*.log;*.txt", false, "data.log.tmp"));
    assert!(matches("[a]+", true, "copy[a]+.txt"));
    assert!(!matches("[a]+", true, "aaa.txt"));
    assert!(matches("*.*", false, "LICENSE"));
    assert!(matches("", false, "README"));
}

#[test]
fn name_wildcards_are_literals_in_text_and_hex_still_matches_bytes() {
    let literal = Query::new(["", "*?+", "", ""], false, false)
        .unwrap()
        .text
        .unwrap();
    let scan = Scan::default();
    assert!(contains(&b"plain *?+ text"[..], &literal, &scan).unwrap());
    assert!(!contains(&b"plain text"[..], &literal, &scan).unwrap());
    let hex = super::Content::compile(
        "4D 5A ?? 00",
        super::Rules {
            hex: true,
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    assert!(contains(&b"MZ\xff\0"[..], &hex, &scan).unwrap());
    assert!(!contains(&b"MZ\0"[..], &hex, &scan).unwrap());
}

#[test]
fn byte_limits_are_inclusive_and_reject_invalid_bounds() {
    let item = |n| Entry::posix("a".into(), Kind::File, n);
    let q = Query::new(["", "", " 5", "7 "], false, false).unwrap();
    assert!(q.accepts(&item(Some(5))));
    assert!(q.accepts(&item(Some(7))));
    assert!(!q.accepts(&item(Some(4))));
    assert!(!q.accepts(&item(Some(8))));
    assert!(!q.accepts(&item(None)));
    for (min, max) in [
        ("-1", ""),
        ("", "10k"),
        ("4", "3"),
        ("18446744073709551616", ""),
    ] {
        assert_eq!(
            Query::new(["", "", min, max], false, false).err(),
            Some("search.error.numbers")
        );
    }
    let huge = "x".repeat(4097);
    for fields in [[huge.as_str(), "", "", ""], ["", huge.as_str(), "", ""]] {
        assert_eq!(
            Query::new(fields, false, false).err(),
            Some("search.error.too_long")
        );
    }
}

#[test]
fn utf8_content_can_cross_every_byte_of_a_block_boundary() {
    let find = |case| {
        Query::new(["", "ёж.[к]", "", ""], false, case)
            .unwrap()
            .text
            .unwrap()
    };
    let insensitive = find(false);
    let exact = find(true);
    let needle = "ЁЖ.[К]".as_bytes();
    let scan = Scan::default();
    for split in 1..needle.len() {
        let mut bytes = vec![0xff; BLOCK - split];
        bytes.extend_from_slice(needle);
        assert!(contains(&bytes[..], &insensitive, &scan).unwrap());
        assert!(!contains(&bytes[..], &exact, &scan).unwrap());
    }
    assert!(!contains("ёжXк".as_bytes(), &insensitive, &scan).unwrap());
    scan.cancel();
    assert!(!contains(needle, &insensitive, &scan).unwrap());
}

struct Tree;

impl FileSource for Tree {
    fn is_remote(&self) -> bool {
        true
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        Ok(path.ends_with("cycle") || path.ends_with("linked.txt"))
    }

    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        let child = |name: &str, kind, size| Entry::posix(dir.join(name), kind, size);
        if dir == Path::new("/root") {
            Ok(vec![
                child("sub", Kind::Folder, None),
                child("cycle", Kind::Folder, None),
                child("linked.txt", Kind::File, Some(4)),
                child("root.txt", Kind::File, Some(4)),
                child(".hidden.txt", Kind::File, Some(4)),
                child("denied.log", Kind::File, Some(8)),
            ])
        } else if dir == Path::new("/root/sub") {
            Ok(vec![
                child("other.bin", Kind::File, Some(6)),
                child("result.TXT", Kind::File, Some(7)),
            ])
        } else {
            panic!("unexpected listing of {dir:?}");
        }
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        let text = if path.ends_with("root.txt") {
            "root"
        } else if path.ends_with("result.TXT") {
            "CONTENT"
        } else if path.ends_with("denied.log") {
            return Err(io::ErrorKind::PermissionDenied.into());
        } else {
            panic!("unexpected read of {path:?}");
        };
        Ok(Box::new(Cursor::new(text)))
    }
}

fn root() -> Location {
    Location {
        path: "/root".into(),
        source: Arc::new(Tree),
    }
}

#[test]
fn walk_obeys_depth_visibility_and_link_rules_before_opening_files() {
    let search = |mask, text, recursive, show_hidden| {
        let (tx, rx) = async_channel::unbounded();
        let query = Query::new([mask, text, "", ""], recursive, false).unwrap();
        let options = PaneOptions {
            show_hidden,
            ..Default::default()
        };
        walk(root(), options, query, Scan::default(), tx);
        let mut found = Batch::default();
        while let Ok(batch) = rx.try_recv() {
            found.hits.extend(batch.hits);
            found.skipped += batch.skipped;
            found.visited += batch.visited;
            found.problem = found.problem.or(batch.problem);
        }
        found
    };
    let direct = search("*.txt", "", false, false);
    assert_eq!(direct.hits, [Path::new("/root/root.txt")]);
    assert_eq!(direct.visited, 3);
    let all = search("*.txt", "", true, true);
    assert_eq!(all.hits.len(), 3);
    assert!(all.hits.contains(&PathBuf::from("/root/.hidden.txt")));
    assert_eq!(all.visited, 6);
    let content = search("*.txt;*.log", "content", true, false);
    assert_eq!(content.hits, [Path::new("/root/sub/result.TXT")]);
    assert_eq!(content.skipped, 1);
    assert!(content.problem.is_some());
}

#[test]
fn remote_results_and_editor_use_the_same_unix_separators() {
    let remote = root().at(PathBuf::from(r"/root/sub\node\file.yml"));
    assert_eq!(remote.display_path(), "/root/sub/node/file.yml");
    assert_eq!(
        super::result_path(&remote.path, Path::new("/root"), true),
        "sub/node/file.yml"
    );
    assert_eq!(
        super::result_path(&remote.path, Path::new("/other"), true),
        "/root/sub/node/file.yml"
    );
    let native = Path::new(r"C:\x\file.yml");
    assert_eq!(
        super::result_path(native, Path::new("/other"), false),
        native.to_string_lossy()
    );
}

#[test]
fn sftp_search_reports_exact_fallback_without_losing_matches() {
    use super::{SearchReason, SearchStep};
    use itinavis_files::{ScanFailure, ServerResult, TextMatches, TreeListing, TreeUpdate};

    struct Server(Option<ScanFailure>);
    impl FileSource for Server {
        fn is_remote(&self) -> bool {
            true
        }
        fn parallel_tree_reads(&self) -> bool {
            true
        }
        fn is_elevated(&self) -> bool {
            self.0 == Some(ScanFailure::Elevated)
        }
        fn probe_tree(
            &self,
            root: &Path,
            levels: Option<u32>,
            check: &dyn Fn() -> io::Result<()>,
            _: Option<&mut dyn FnMut(TreeUpdate)>,
        ) -> ServerResult<TreeListing> {
            check()?;
            assert!(!self.is_elevated());
            assert_eq!(levels, Some(3));
            if let Some(reason) = self.0 {
                return Ok(Err(reason));
            }
            let mut item = Entry::posix(root.join("match"), Kind::File, Some(5));
            item.metadata.permissions = Some(0o444);
            item.metadata.uid = Some(12);
            item.metadata.gid = Some(42);
            Ok(Ok([(root.to_owned(), vec![item])].into()))
        }
        fn is_link(&self, _: &Path) -> io::Result<bool> {
            Ok(false)
        }
        fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
            assert!(self.0.is_some(), "find succeeded, no SFTP listing expected");
            let mut item = Entry::posix(dir.join("match"), Kind::File, Some(5));
            item.metadata.permissions = Some(0o444);
            Ok(vec![item])
        }
        fn probe_text(
            &self,
            _: &Path,
            _: &[PathBuf],
            _: &str,
            _: bool,
            _: &dyn Fn() -> io::Result<()>,
        ) -> ServerResult<TextMatches> {
            assert!(self.0.is_none(), "grep requires a verified inventory");
            Ok(Err(ScanFailure::MissingGrep))
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
            Ok(Box::new(Cursor::new(b"hello")))
        }
    }

    for reason in [
        None,
        Some(ScanFailure::Permission),
        Some(ScanFailure::Timeout),
        Some(ScanFailure::Elevated),
    ] {
        let (tx, rx) = async_channel::unbounded();
        let mut query = Query::new(["match", "hello", "", ""], true, false).unwrap();
        query.depth = 2;
        query.rules.readonly = super::query::Attr::Required;
        let root = Location {
            path: "/root".into(),
            source: Arc::new(Server(reason)),
        };
        walk(root, PaneOptions::default(), query, Scan::default(), tx);
        let batches: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(
            batches.iter().map(|b| b.hits.len()).sum::<usize>(),
            1,
            "{reason:?}"
        );
        assert!(
            batches
                .iter()
                .all(|b| b.problem.is_none() && b.skipped == 0)
        );
        assert_eq!(
            batches.iter().find_map(|b| b.find_reason),
            reason.map(SearchReason::Scan)
        );
        assert_eq!(
            batches.iter().any(|b| b.step == Some(SearchStep::Find)),
            reason != Some(ScanFailure::Elevated)
        );
        assert_eq!(
            batches.iter().find_map(|b| b.grep_reason),
            Some(if reason.is_none() {
                SearchReason::Scan(ScanFailure::MissingGrep)
            } else {
                SearchReason::Unverified
            })
        );
    }
}

#[test]
fn server_inventory_filters_before_grep_and_only_reads_unresolved_matches() {
    struct Server;
    impl FileSource for Server {
        fn parallel_tree_reads(&self) -> bool {
            true
        }
        fn is_remote(&self) -> bool {
            true
        }
        fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
            panic!("a complete remote inventory needs no per-folder requests")
        }
        fn flat_tree(
            &self,
            base: &Path,
            check: &dyn Fn() -> io::Result<()>,
        ) -> io::Result<Option<itinavis_files::TreeListing>> {
            check()?;
            let sub = base.join("sub");
            let file = |name| Entry::posix(sub.join(name), Kind::File, Some(12));
            Ok(Some(
                [
                    (
                        base.to_owned(),
                        vec![Entry::posix(sub.clone(), Kind::Folder, None)],
                    ),
                    (
                        sub.clone(),
                        vec![
                            file("hit.txt"),
                            file("miss.txt"),
                            file("utf16.txt"),
                            file("ignored.bin"),
                        ],
                    ),
                ]
                .into(),
            ))
        }
        fn search_text(
            &self,
            base: &Path,
            paths: &[PathBuf],
            text: &str,
            case: bool,
            check: &dyn Fn() -> io::Result<()>,
        ) -> io::Result<Option<std::collections::HashMap<PathBuf, bool>>> {
            check()?;
            assert_eq!(base, Path::new("/root"));
            assert_eq!(text, "hello");
            assert!(!case);
            assert_eq!(paths.len(), 3);
            assert!(paths.iter().all(|p| p.extension().unwrap() == "txt"));
            Ok(Some(
                [
                    (base.join("sub/hit.txt"), true),
                    (base.join("sub/miss.txt"), false),
                ]
                .into(),
            ))
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
            assert_eq!(path, Path::new("/root/sub/utf16.txt"));
            Ok(Box::new(Cursor::new(b"\xff\xfeH\0e\0l\0l\0o\0")))
        }
    }

    let (tx, rx) = async_channel::unbounded();
    let q = Query::new(["txt", "hello", "", ""], true, false).unwrap();
    walk(
        Location {
            path: "/root".into(),
            source: Arc::new(Server),
        },
        PaneOptions::default(),
        q,
        Scan::default(),
        tx,
    );
    let batches = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
    assert!(batches.iter().any(|b| b.server_text));
    assert_eq!(batches[0].step, Some(super::SearchStep::Find));
    assert_eq!(batches.iter().map(|b| b.sftp_reads).sum::<usize>(), 1);
    assert_eq!(
        batches.iter().find_map(|b| b.first_read.as_deref()),
        Some(Path::new("/root/sub/utf16.txt"))
    );
    assert!(
        batches
            .iter()
            .any(|b| b.step == Some(super::SearchStep::Grep))
    );
    assert!(
        batches
            .iter()
            .any(|b| b.grep_reason == Some(super::SearchReason::UncertainText))
    );
    let hits = batches.into_iter().flat_map(|b| b.hits).collect::<Vec<_>>();
    assert_eq!(
        hits,
        [
            Path::new("/root/sub/hit.txt"),
            Path::new("/root/sub/utf16.txt")
        ]
    );
}

#[test]
fn selected_text_search_limits_find_to_selected_subtrees_and_inverts_grep_hits() {
    use itinavis_files::{ServerResult, TextMatches, TreeListing, TreeUpdate};

    struct Server;
    impl FileSource for Server {
        fn is_remote(&self) -> bool {
            true
        }
        fn parallel_tree_reads(&self) -> bool {
            true
        }
        fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
            panic!("verified inventory should cover the selection")
        }
        fn probe_tree(
            &self,
            root: &Path,
            levels: Option<u32>,
            _: &dyn Fn() -> io::Result<()>,
            _: Option<&mut dyn FnMut(TreeUpdate)>,
        ) -> ServerResult<TreeListing> {
            let file = Entry::posix(root.join("file"), Kind::File, Some(10));
            let items = if root == Path::new("/root") {
                assert_eq!(levels, Some(1));
                vec![
                    file,
                    Entry::posix(root.join("selected"), Kind::Folder, None),
                    Entry::posix(root.join("excluded"), Kind::Folder, None),
                    Entry::posix(root.join("other"), Kind::File, Some(10)),
                ]
            } else {
                assert_eq!(root, Path::new("/root/selected"));
                assert_eq!(levels, Some(2));
                vec![file]
            };
            Ok(Ok([(root.to_owned(), items)].into()))
        }
        fn probe_text(
            &self,
            root: &Path,
            paths: &[PathBuf],
            text: &str,
            _: bool,
            _: &dyn Fn() -> io::Result<()>,
        ) -> ServerResult<TextMatches> {
            assert_eq!(paths, [root.join("file")]);
            assert_eq!(text, "hello\tworld");
            Ok(Ok([(paths[0].clone(), root == Path::new("/root"))].into()))
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
            panic!("grep resolved both files")
        }
    }

    let (tx, rx) = async_channel::unbounded();
    let rules = super::Rules {
        selected: true,
        negative: true,
        escapes: true,
        ..Default::default()
    };
    let q = Query::compile(
        ["", r"hello\tworld", "", "", "", "2", "", "", "", "", ""],
        rules,
        [PathBuf::from("/root/file"), PathBuf::from("/root/selected")].into(),
    )
    .unwrap();
    walk(
        Location {
            path: "/root".into(),
            source: Arc::new(Server),
        },
        PaneOptions::default(),
        q,
        Scan::default(),
        tx,
    );
    let batches = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
    assert!(
        batches
            .iter()
            .all(|b| b.find_reason.is_none() && b.grep_reason.is_none() && b.sftp_reads == 0)
    );
    assert_eq!(batches.iter().filter(|b| b.server_text).count(), 2);
    assert_eq!(
        batches.into_iter().flat_map(|b| b.hits).collect::<Vec<_>>(),
        [PathBuf::from("/root/selected/file")]
    );
}

#[test]
fn cancelled_walk_does_not_publish_matches() {
    let (tx, rx) = async_channel::unbounded();
    let q = Query::new(["", "", "", ""], true, false).unwrap();
    let scan = Scan::default();
    scan.cancel();
    walk(root(), PaneOptions::default(), q, scan, tx);
    assert!(rx.is_empty());
}

fn frame(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    event: impl FnOnce(&mut Window, &mut App),
) {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        event(win, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

async fn open_search(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<FilePane>) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1024.), px(720.)));
    cx.run_until_parked();
    frame(cx, window, |win, cx| {
        pane.update(cx, |p, cx| {
            p.set_filter("*.log", cx);
            p.search_files(win, cx);
        });
        win.render_frame(cx);
    });
    (window, pane)
}

#[gpui_kit::test]
async fn dialog_finds_nested_result_and_reveals_it_in_the_originating_pane(
    cx: &mut TestAppContext,
) {
    let (window, pane) = open_search(cx).await;
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search_mask").focused(), Some(true));
        win.input("*.txt", cx);
        win.press("enter", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(
            win.try_find("search-go").is_some(),
            "Enter closed the dialog"
        );
        assert!(
            win.try_find(("search-result", 1usize)).is_some(),
            "expected two matching names"
        );
        win.press("down", cx);
        win.input("x", cx);
        win.press("enter", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search_mask").value(), Some("*.txtx"));
        assert!(win.try_find(("search-result", 0usize)).is_none());
        win.press("backspace", cx);
        win.click("search_content", cx);
        win.input("content", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search_mask").value(), Some("*.txt"));
        assert_eq!(win.find("search_content").value(), Some("content"));
        win.click("search-go", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.try_find(("search-result", 1usize)).is_none());
        win.click(("search-result", 0usize), cx);
    });
    pane.update(cx, |p, _| {
        assert!(p.filter().is_empty());
        assert_eq!(p.folder.path, Path::new("/root/sub"));
        assert_eq!(p.current().unwrap().path, Path::new("/root/sub/result.TXT"));
    });
}

#[gpui_kit::test]
async fn name_and_content_search_share_case_and_preserve_explicit_exact_match(
    cx: &mut TestAppContext,
) {
    let (window, _) = open_search(cx).await;
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search-name-exact").checked(), Some(false));
        win.click("search-name-exact", cx);
        win.click("search-case", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search-content-case").checked(), Some(true));
        assert_eq!(win.find("search-name-exact").checked(), Some(true));
        win.click("search-content-case", cx);
        win.click("search-name-regex", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search-case").checked(), Some(false));
        assert_eq!(win.find("search-name-exact").disabled(), Some(true));
        win.click("search-name-regex", cx);
        win.click("search_content", cx);
        win.input("line", cx);
        win.render_frame(cx);
        win.click("search-content-newline", cx);
        win.input("two", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search_content").value(), Some("line\ntwo"));
        assert_eq!(win.find("search-name-exact").checked(), Some(true));
        win.click("search.content.hex", cx);
    });
    frame(cx, window, |win, _| {
        assert!(win.try_find("search-content-newline").is_none());
        assert!(win.try_find("search.content.regex").is_none());
        assert!(win.try_find("search.content.whole").is_none());
        assert!(win.try_find("search-content-case").is_none());
    });
}

#[gpui_kit::test]
async fn criteria_tabs_keep_values_and_apply_hidden_filters(cx: &mut TestAppContext) {
    let (window, _) = open_search(cx).await;
    frame(cx, window, |win, cx| {
        win.input("*.txt", cx);
        win.click("search.advanced", cx);
    });
    frame(cx, window, |win, cx| {
        win.click("search_min_size", cx);
        win.input("7", cx);
        win.click("search.general", cx);
    });
    frame(cx, window, |win, cx| {
        win.click("search_content", cx);
        win.input("^cont", cx);
        win.click("search.content.regex", cx);
    });
    for tab in [
        "search.advanced",
        "search.plugins",
        "search.presets",
        "search.general",
    ] {
        frame(cx, window, |win, cx| win.click(tab, cx));
    }
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("search_mask").value(), Some("*.txt"));
        assert_eq!(win.find("search_content").value(), Some("^cont"));
        win.click("search-go", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.find(("search-result", 0usize)).visible());
        assert!(win.try_find(("search-result", 1usize)).is_none());
        win.click("search.reset", cx);
    });
    frame(cx, window, |win, _| {
        assert_eq!(win.find("search_mask").value(), Some(""));
        assert!(win.try_find(("search-result", 0usize)).is_none());
    });
}

#[gpui_kit::test]
async fn dialog_down_and_enter_open_the_highlighted_result(cx: &mut TestAppContext) {
    let (window, pane) = open_search(cx).await;
    frame(cx, window, |win, cx| win.input("*.txt", cx));
    frame(cx, window, |win, cx| win.press("enter", cx));
    frame(cx, window, |win, cx| {
        assert!(win.try_find(("search-result", 1usize)).is_some());
        win.press("down", cx);
        win.press("down", cx);
        win.press("enter", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.try_find("search-go").is_none());
        assert_eq!(
            pane.read(cx).current().unwrap().path,
            Path::new("/root/sub/result.TXT")
        );
    });
}

#[gpui_kit::test]
async fn stale_results_cannot_change_a_locked_or_navigated_pane(cx: &mut TestAppContext) {
    let (window, pane) = open_search(cx).await;
    frame(cx, window, |win, cx| {
        win.input("result", cx);
        win.press("enter", cx);
    });
    pane.update(cx, |p, cx| p.set_path_locked(true, cx));
    for folder in ["/root", "/root/sub"] {
        frame(cx, window, |win, cx| {
            win.click(("search-result", 0usize), cx)
        });
        frame(cx, window, |win, cx| {
            assert!(win.find("search-go").visible());
            assert_eq!(pane.read(cx).folder.path, Path::new(folder));
            assert_eq!(pane.read(cx).filter(), "*.log");
        });
        if folder == "/root" {
            pane.update(cx, |p, cx| {
                p.set_path_locked(false, cx);
                p.go_to("/root/sub".into(), cx);
            });
            cx.run_until_parked();
        }
    }
}

#[gpui_kit::test]
async fn dialog_stop_then_escape_keeps_the_current_folder(cx: &mut TestAppContext) {
    let (window, pane) = open_search(cx).await;
    frame(cx, window, |win, cx| {
        win.click("search-go", cx);
        win.render_frame(cx);
        win.click("search-go", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.try_find(("search-result", 0usize)).is_none());
        assert!(win.find("search-go").visible());
        win.press("escape", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.try_find("search-go").is_none());
        assert_eq!(pane.read(cx).folder.path, Path::new("/root"));
        assert_eq!(pane.read(cx).filter(), "*.log");
    });
}

#[gpui_kit::test]
async fn result_filter_switches_modes_and_recovers_from_invalid_regex(cx: &mut TestAppContext) {
    let (window, _) = open_search(cx).await;
    frame(cx, window, |win, cx| {
        win.input("*.txt", cx);
        win.press("enter", cx);
    });
    frame(cx, window, |win, cx| {
        win.click("result-filter", cx);
        win.input("res", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(
            win.find(("search-result", 0usize))
                .label()
                .unwrap()
                .ends_with("result.TXT")
        );
        win.click("result-exact", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.try_find(("search-result", 0usize)).is_none());
        win.click("result-regex", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.find(("search-result", 0usize)).visible());
        win.click("result-filter", cx);
        win.press("secondary-a", cx);
        win.input("[", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.find("result-filter-error").visible());
        assert!(win.try_find(("search-result", 0usize)).is_none());
        win.within("result-filter").click("clean", cx);
    });
    frame(cx, window, |win, _| {
        assert!(win.try_find("result-filter-error").is_none());
        assert!(win.find(("search-result", 1usize)).visible());
    });
}

#[gpui_kit::test]
async fn result_sort_filter_copy_and_remove_keep_the_source_intact(cx: &mut TestAppContext) {
    let (window, pane) = open_search(cx).await;
    frame(cx, window, |win, cx| {
        win.input("*.txt", cx);
        win.press("enter", cx);
    });
    let menu_action = |cx: &mut TestAppContext, row: Option<usize>, action| {
        frame(cx, window, |win, cx| match row {
            Some(row) => win.right_click(("search-result", row), cx),
            None => win.press("shift-f10", cx),
        });
        frame(cx, window, |win, cx| {
            let mut menu = win.within("popup-menu");
            let action = menu.find_by_label(&itinavis::label(action));
            menu.click(action.path().last().unwrap().clone(), cx);
        });
    };
    frame(cx, window, |win, cx| win.click("search.results.name", cx));
    frame(cx, window, |win, _| {
        let first = win.find(("search-result", 0usize));
        assert!(first.label().unwrap().ends_with("result.TXT"));
    });
    menu_action(cx, Some(0), "search.results.copy_all");
    let base = Path::new("/root");
    let first = base.join("sub").join("result.TXT");
    let second = base.join("root.txt");
    frame(cx, window, |win, cx| {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert_eq!(
            text.lines().map(Path::new).collect::<Vec<_>>(),
            [first.as_path(), second.as_path()]
        );
        win.click("search.results.path", cx);
    });
    frame(cx, window, |win, _| {
        assert_eq!(
            win.find(("search-result", 0usize)).label(),
            Some("root.txt")
        );
    });
    frame(cx, window, |win, cx| {
        // Sorting kept the cursor on result.TXT, now the second row.
        win.click("result-filter", cx);
        for _ in 0..8 {
            win.press("tab", cx);
            win.render_frame(cx);
            if win.find(("search-result", 1usize)).focused() == Some(true) {
                break;
            }
        }
        assert_eq!(win.find(("search-result", 1usize)).focused(), Some(true));
        win.press("up", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find(("search-result", 0usize)).focused(), Some(true));
        win.press("down", cx);
    });
    frame(cx, window, |win, _| {
        assert_eq!(win.find(("search-result", 1usize)).focused(), Some(true));
    });
    menu_action(cx, None, "search.results.copy");
    frame(cx, window, |win, cx| {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert_eq!(Path::new(&text), first);
        win.click("result-filter", cx);
        win.input("sub/res", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.try_find(("search-result", 1usize)).is_none());
        assert!(
            win.find(("search-result", 0usize))
                .label()
                .unwrap()
                .ends_with("result.TXT")
        );
        win.within("result-filter").click("clean", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("result-filter").value(), Some(""));
        assert_eq!(
            win.find(("search-result", 0usize)).label(),
            Some("root.txt")
        );
        assert!(win.find(("search-result", 1usize)).visible());
        win.click("result-filter", cx);
        win.input("sub/res", cx);
    });
    menu_action(cx, Some(0), "search.results.remove");
    frame(cx, window, |win, cx| {
        assert!(win.try_find(("search-result", 0usize)).is_none());
        assert_eq!(pane.read(cx).folder.path, base);
        win.click("result-filter", cx);
        win.press("enter", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(win.find("result-filter").value(), Some("sub/res"));
        win.press("secondary-a", cx);
        win.input("ROOT.TXT", cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(
            win.find(("search-result", 0usize)).label(),
            Some("root.txt")
        );
        win.press("enter", cx);
    });
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, base);
        assert_eq!(p.current().unwrap().path, second);
    });
}

#[gpui_kit::test]
async fn result_f3_previews_the_exact_item_after_the_directory_load(cx: &mut TestAppContext) {
    let (window, pane) = open_search(cx).await;
    let previews = cx.new(|cx| {
        cx.subscribe(&pane, |paths: &mut Vec<_>, pane, event, cx| {
            if matches!(event, crate::PaneEvent::OpenFile) {
                paths.push(pane.read(cx).selected_file_path().unwrap().to_owned());
            }
        })
        .detach();
        Vec::new()
    });
    frame(cx, window, |win, cx| {
        win.input("*.txt", cx);
        win.press("enter", cx);
    });
    frame(cx, window, |win, cx| {
        win.click("result-filter", cx);
        win.input("result", cx);
    });
    frame(cx, window, |win, cx| win.press("f3", cx));
    frame(cx, window, |win, cx| {
        assert!(win.try_find("search-go").is_none());
        assert_eq!(pane.read(cx).folder.path, Path::new("/root/sub"));
        assert_eq!(previews.read(cx), &[PathBuf::from("/root/sub/result.TXT")]);
    });
}

#[gpui_kit::test]
async fn result_panel_keeps_the_filtered_order_and_navigates_the_real_pane(
    cx: &mut TestAppContext,
) {
    let (window, pane) = open_search(cx).await;
    let source = cx.update(|cx| pane.read(cx).folder.source.clone());
    frame(cx, window, |win, cx| win.click("search-go", cx));
    frame(cx, window, |win, cx| {
        win.click("result-filter", cx);
        win.input(".txt", cx);
    });
    frame(cx, window, |win, cx| win.click("search.results.name", cx));
    frame(cx, window, |win, cx| win.click("search-show-panel", cx));
    frame(cx, window, |win, cx| {
        assert!(win.try_find("search-go").is_none());
        assert!(win.try_find(("search-panel-hit", 2usize)).is_none());
        assert_eq!(
            win.find(("search-panel-hit", 1usize)).label(),
            Some("root.txt")
        );
        assert!(
            win.find(("search-panel-hit", 0usize))
                .label()
                .unwrap()
                .ends_with("result.TXT")
        );
        win.click("search-panel-toggle", cx);
    });
    frame(cx, window, |win, cx| {
        assert!(win.try_find(("search-panel-hit", 0usize)).is_none());
        win.click("search-panel-toggle", cx);
    });
    frame(cx, window, |win, cx| {
        win.click(("search-panel-hit", 0usize), cx)
    });
    frame(cx, window, |win, cx| {
        assert_eq!(
            pane.read(cx).selected_file_path(),
            Some(Path::new("/root/sub/result.TXT"))
        );
        win.click(("search-panel-hit", 1usize), cx);
    });
    frame(cx, window, |win, cx| {
        assert_eq!(
            pane.read(cx).selected_file_path(),
            Some(Path::new("/root/root.txt"))
        );
        assert!(Arc::ptr_eq(&source, &pane.read(cx).folder.source));
        win.click("search-panel-close", cx);
    });
    frame(cx, window, |win, _| {
        assert!(win.try_find("search-panel-toggle").is_none());
    });
}
