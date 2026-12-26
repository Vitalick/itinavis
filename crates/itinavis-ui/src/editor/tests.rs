use super::{Arc, Document, LocalFiles, Location, Workspace, bind_keys};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, TestAppContext, component::WindowExt};

mod search;

#[gpui_kit::test]
async fn toolbar_keeps_modes_and_moves_commands_without_duplicating_them(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        owner.update(cx, |w, cx| w.edit_document(true, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    for (width, narrow) in [(780., true), (2360., false), (780., true)] {
        cx.simulate_window_resize(window, size(px(width), px(780.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let bounds = win.find("editor-toolbar").bounds();
            let preview = win.find("editor.preview").bounds();
            for key in ["editor.save", "editor.undo", "editor.find", "editor.close"] {
                let button = win.find(key).bounds();
                assert!(
                    button.right() <= bounds.right(),
                    "{width} {key} {button:?} {bounds:?}"
                );
                assert_eq!(button.top(), preview.top());
            }
            assert_eq!(win.try_find("editor.more").is_some(), narrow);
            assert_eq!(win.try_find("editor.versions.base").is_none(), narrow);
            if narrow {
                let size = win.find("editor.find").bounds().size;
                assert_eq!(preview.size, size);
                assert_eq!(win.find("editor.edit").bounds().size, size);
                win.click("editor.more", cx);
                win.render_frame(cx);
                let mut menu = win.within("popup-menu");
                let button = menu.find_by_label(&itinavis::label("editor.wrap"));
                menu.click(button.path().last().unwrap().clone(), cx);
            } else {
                win.click("editor.wrap", cx);
            }
            win.render_frame(cx);
            win.click("editor.preview", cx);
            win.render_frame(cx);
            assert_eq!(win.find("editor.preview").bounds(), preview);
            assert_eq!(win.find("editor.preview").checked(), Some(true));
            win.click("editor.edit", cx);
            win.render_frame(cx);
            assert_eq!(win.find("editor.edit").checked(), Some(true));
        })
        .unwrap();
        cx.run_until_parked();
    }
    let input = cx
        .update_window(window, |_, win, cx| {
            let editor = owner.read(cx).editor.clone().unwrap();
            assert!(!editor.read(cx).tabs[0].wrap);
            let input = editor.read(cx).tabs[0].input.clone();
            win.input("test", cx);
            win.render_frame(cx);
            assert_eq!(input.read(cx).value().as_ref(), "test");
            win.click("editor.undo", cx);
            input
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(input.read(cx).value().is_empty());
        win.click("editor.find", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("search-bar").visible());
        assert!(win.find("search-query").visible());
        assert_eq!(input.read(cx).search_activation_revision(), 0);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn reopening_through_sudo_uses_a_separate_editor_and_writes_through_that_channel(
    cx: &mut TestAppContext,
) {
    use itinavis_files::{Entry, EntryMetadata, FileSource};
    use std::{
        io::{self, Read},
        path::Path,
        sync::Mutex,
    };

    struct Channel(bool, Arc<Mutex<Vec<u8>>>);
    impl FileSource for Channel {
        fn is_remote(&self) -> bool {
            true
        }
        fn is_elevated(&self) -> bool {
            self.0
        }
        fn transfer_endpoint(&self) -> Option<(&str, u16)> {
            Some(("test", 22))
        }
        fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
            LocalFiles.list(path)
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
            let bytes = std::fs::read(path)?;
            if !self.0 && path.ends_with("config.yml") {
                self.1.lock().unwrap().clone_from(&bytes);
            }
            Ok(Box::new(io::Cursor::new(bytes)))
        }
        fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
            LocalFiles.transfer_info(path)
        }
        fn write_new(&self, path: &Path, input: &mut dyn Read) -> io::Result<()> {
            if !self.0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            LocalFiles.write_new(path, input)
        }
        fn set_file_info(
            &self,
            path: &Path,
            meta: &EntryMetadata,
            time: bool,
            attrs: bool,
        ) -> io::Result<()> {
            LocalFiles.set_file_info(path, meta, time, attrs)
        }
        fn replace_file(&self, stage: &Path, target: &Path) -> io::Result<()> {
            LocalFiles.replace_file(stage, target)
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let path = temp.path().join("config.yml");
    std::fs::write(&path, "value: old\n").unwrap();
    let read = Arc::new(Mutex::new(Vec::new()));
    let file = |sudo| Location {
        source: Arc::new(Channel(sudo, read.clone())),
        path: path.clone(),
    };
    let ordinary = file(false);
    let elevated = file(true);
    assert!(ordinary.same_storage(&elevated));
    assert!(!super::same_document(&ordinary, &elevated));
    assert!(!super::same_document(&ordinary, &file(false)));
    assert!(super::same_document(&ordinary, &ordinary.clone()));

    let remote = ordinary.at(folder.path.clone());
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| {
                    let mut w = Workspace::open_workspace(folder, true, win, cx);
                    w.add_files(0, remote, win, cx);
                    w
                })
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for action in ["down", "f3"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(read.lock().unwrap().as_slice(), b"value: old\n");
    for (i, location) in [ordinary, elevated].into_iter().enumerate() {
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            owner.update(cx, |w, cx| {
                w.present_document(Document::open(location).unwrap(), win, cx)
            });
            let editor = owner.read(cx).editor.clone().unwrap();
            editor.update(cx, |ed, cx| {
                assert_eq!(ed.active, i);
                ed.tabs[i]
                    .input
                    .update(cx, |input, cx| input.set_value("value: edited\n", win, cx));
            });
            win.render_frame(cx);
            win.click("editor.save", cx);
            assert!(win.has_active_dialog(cx));
            win.render_frame(cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let editor = owner.read(cx).editor.as_ref().unwrap().read(cx);
            assert_eq!(editor.tabs.len(), i + 1);
            assert!(editor.tabs[0].dirty(cx));
            assert!(editor.tabs[0].save_error.is_some());
            if i == 0 {
                assert_eq!(std::fs::read_to_string(&path).unwrap(), "value: old\n");
                assert!(win.find("doc-save-error").visible());
            } else {
                assert_eq!(std::fs::read_to_string(&path).unwrap(), "value: edited\n");
                assert!(!editor.tabs[1].dirty(cx));
                assert!(editor.tabs[1].save_error.is_none());
            }
        })
        .unwrap();
    }
    // Close the editor surface and request F3 again in the ordinary session.
    // This must actually read the saved file, not reuse its earlier preview.
    read.lock().unwrap().clear();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            w.dismiss_preview();
            win.focus(&w.focus, cx);
        });
        win.render_frame(cx);
        win.press("f3", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(read.lock().unwrap().as_slice(), b"value: edited\n");
}

#[gpui_kit::test]
async fn document_window_reuses_tabs_and_guards_drafts(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let file = folder.at(folder.path.join("letters.js"));
    let body = format!("{}\nconst value = 42;", "// source\n".repeat(2400));
    std::fs::write(&file.path, &body).unwrap();
    let start = folder.clone();
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Mac,
        target: gpui_kit::PlatformTarget::Native,
    });
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(start, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for action in ["down", "f3"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let target = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let target = owner.read(cx).preview.as_ref().unwrap().target;
            assert!(win.find("preview-edit").visible());
            win.click("preview-edit", cx);
            target
        })
        .unwrap();
    cx.run_until_parked();
    let view = cx.update(|cx| {
        let preview = owner.read(cx).preview.as_ref().unwrap();
        assert_eq!(preview.target, target);
        assert!(preview.editing);
        owner.read(cx).editor.clone().unwrap().downgrade()
    });
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        win.render_frame(cx);
        assert!(win.find("editor.save").visible());
        owner.update(cx, |w, cx| {
            let mut next = w.settings.clone();
            next.viewers.download_mib = 1;
            w.publish_settings(next, cx);
        });
        view.update(cx, |s, cx| {
            assert_eq!(s.rules.download_mib, 1);
            s.add(Document::open(file.clone()).unwrap(), win, cx);
            assert_eq!(s.tabs.len(), 1);
            assert_eq!(
                s.tabs[0].input.read(cx).language_name().as_ref(),
                "javascript"
            );
            assert_eq!(s.tabs[0].input.read(cx).value().as_ref(), body);
            s.toggle_mode(win, cx);
            assert!(s.preview.is_some());
            s.toggle_mode(win, cx);
            assert!(s.preview.is_none());
            s.add(Document::draft(folder.clone()), win, cx);
            assert_eq!(s.tabs.len(), 2);
            s.tabs[1]
                .input
                .update(cx, |i, cx| i.set_value("draft", win, cx));
            assert!(!s.close(true, win, cx));
            assert!(win.has_active_dialog(cx));
            win.close_dialog(cx);
            s.commit(Some("draft.txt".into()), win, cx);
        })
        .unwrap();
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("draft.txt")).unwrap(),
        "draft"
    );
    cx.update(|cx| {
        assert!(
            view.upgrade()
                .unwrap()
                .read(cx)
                .tabs
                .iter()
                .all(|t| !t.dirty(cx))
        )
    });
    for key in ["cmd-s", "ctrl-s"] {
        let before = std::fs::read_to_string(temp.path().join("draft.txt")).unwrap();
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            view.update(cx, |s, cx| {
                s.select(1, win, cx);
                s.tabs[1]
                    .input
                    .update(cx, |i, cx| i.set_value(key, win, cx));
            })
            .unwrap();
            win.press(key, cx);
            assert!(win.has_active_dialog(cx));
            assert_eq!(
                std::fs::read_to_string(temp.path().join("draft.txt")).unwrap(),
                before
            );
            win.render_frame(cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            std::fs::read_to_string(temp.path().join("draft.txt")).unwrap(),
            key
        );
    }
    cx.update_window(window, |_, win, cx| {
        win.press("cmd-shift-s", cx);
        assert!(win.has_active_dialog(cx));
        win.close_dialog(cx);
        view.update(cx, |editor, cx| {
            editor.tabs[1]
                .input
                .update(cx, |i, cx| i.set_value("unfinished", win, cx));
        })
        .unwrap();
        owner.update(cx, |w, _| {
            w.settings.confirm_quit = false;
            w.dismiss_preview();
        });
    })
    .unwrap();
    let (other, _) = cx
        .update(|cx| Workspace::workspace_window(folder, cx))
        .await
        .unwrap();
    let quit = |cx: &mut TestAppContext| {
        cx.update_window(other, |_, win, cx| {
            win.render_frame(cx);
            win.press("cmd-q", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(cx.windows().len(), 2));
    };
    quit(cx);
    cx.update_window(window, |_, win, cx| {
        assert!(win.has_active_dialog(cx));
        win.render_frame(cx);
        win.click("exit-cancel", cx);
        owner.update(cx, |w, cx| w.show_documents(cx));
        assert_eq!(
            view.upgrade().unwrap().read(cx).tabs[1]
                .input
                .read(cx)
                .value()
                .as_ref(),
            "unfinished"
        );
    })
    .unwrap();
    cx.run_until_parked();
    quit(cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("exit-confirm", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(cx.windows().is_empty()));
}
