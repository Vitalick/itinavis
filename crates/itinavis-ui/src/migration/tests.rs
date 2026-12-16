use super::{Settings, backup_file, config_file, current, publish, restore};
use std::fs;
#[test]
fn rejection_leaves_both_active_and_previous_profiles_intact() {
    let initial = Settings::default();
    initial.save().unwrap();
    let raw = current().unwrap();
    let mut draft = initial.clone();
    draft.command = !initial.command;
    let imported = publish(&initial, &raw, draft).unwrap().unwrap();
    let saved = current().unwrap();
    assert!(
        publish(&imported, &saved, imported.clone())
            .unwrap()
            .is_none()
    );
    fs::create_dir(backup_file(true).unwrap()).unwrap();
    assert!(publish(&imported, &saved, initial.clone()).is_err());
    assert_eq!(current().unwrap(), saved);
    let restored = restore(&imported, &saved).unwrap();
    assert_eq!(restored.command, initial.command);
    assert_eq!(current().unwrap(), raw);
    fs::write(config_file("appearance").unwrap(), r#"{"version":42}"#).unwrap();
    assert!(publish(&initial, &raw, imported.clone()).is_err());
    assert!(publish(&initial, &current().unwrap(), imported).is_err());
    assert_eq!(current().unwrap().unwrap(), br#"{"version":42}"#);
}

use crate::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn read_preview_cancel_apply_and_explicit_open_are_separate(cx: &mut TestAppContext) {
    let temp = crate::tests::unlinked_tempdir();
    let here = temp.path();
    let a = here.join("Документы");
    let b = here.join("Files");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let file = here.join("sample.ini");
    let data = format!(
        "[Configuration]\r\nDirBrackets=3\r\nShowHiddenSystem=3\r\n[Colors]\r\nForeColor=255\r\n[left]\r\npath={}\r\nshow=3\r\nuserspec=*.txt\r\n[lefttabs]\r\nactivecaption=Пример\r\nactivelocked=1\r\n0_path=\\\\host\\share\r\n[right]\r\npath={}\r\nShowAllDetails=0\r\n[Command line history]\r\n0=secret",
        a.display(),
        b.display()
    );
    fs::write(&file, &data).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: here.to_owned(),
    };
    let mut settings = Settings::read();
    settings.configured = true;
    settings.save().unwrap();
    let original = current().unwrap();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    cx.run_until_parked();
    let step = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match id {
                "open" => w.update(cx, |w, cx| w.import_dialog(win, cx)),
                "enter-path" => {
                    win.click("import-path", cx);
                    win.input(&file.display().to_string(), cx);
                }
                "skip-colors" => {
                    win.click(("import-section", 0usize), cx);
                }
                _ => {
                    assert!(win.find(id).visible(), "{id}");
                    win.click(id, cx);
                }
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(330));
        cx.run_until_parked();
    };
    for key in ["open", "enter-path", "import-read", "import-cancel"] {
        step(cx, key);
    }
    assert_eq!(current().unwrap(), original);
    for key in [
        "open",
        "enter-path",
        "import-read",
        "skip-colors",
        "import-apply",
    ] {
        step(cx, key);
    }
    let stored = Settings::read();
    assert!(stored.options.brackets && stored.options.trailing_separator);
    assert!(!stored.options.show_hidden && stored.options.show_system);
    assert_eq!(
        stored.columns.light.foreground,
        settings.columns.light.foreground
    );
    assert_eq!(stored.imported.tabs[0].len(), 2);
    assert!(
        !String::from_utf8(current().unwrap().unwrap())
            .unwrap()
            .contains("secret")
    );
    cx.update(|cx| assert_eq!(w.read(cx).files.len(), 1));
    for _ in 0..2 {
        step(cx, "open");
        step(cx, "import-open-tabs");
        cx.update(|cx|{
            let w=w.read(cx);
            assert_eq!(w.files.len(),3);
            assert_eq!(w.groups.len(),2);
            assert_eq!(w.active_pane(cx).folder().path,a);
            assert_eq!(w.active_pane(cx).filter(),"*.txt");
            assert!(w.active_pane(cx).path_locked() && w.files[&w.active].pinned);
            assert_eq!(w.files[&w.active].title.as_deref(),Some("Пример"));
            assert!(w.files.values().any(|slot|slot.pane.read(cx).folder().path==b && slot.pane.read(cx).brief()));
        });
    }
    assert_eq!(fs::read_to_string(file).unwrap(), data);
}

#[test]
fn explicit_font_substitution_and_imported_columns_are_reversible_and_idempotent() {
    use super::itinavis_import::{Charset, Display};
    use super::plan::Preview;
    use super::reader::parse;
    use itinavis_files_ui::Navigation;
    let profile = parse(
        r#"[Configuration]
ShowHiddenSystem=0
[Layout]
DriveBar1=1
DriveBar2=0
[AllResolutions]
Fontname=Missing family
[CustomFields]
Titles=Проверка
Contents1=[=tc.size]\n[=tc.owner]
Widths1=120,65,123,72
[left]
path=D:\Фото
ShowAllDetails=1
SpecialView=3
sortorder=2
negative Sortorder=1
[right]
ShowAllDetails=2
[LeftTabs]
0_path=D:\Фото
1_path=\\host\share
"#
        .as_bytes(),
        Charset::Utf8,
        Display::default(),
    )
    .unwrap();
    let mut before = Settings::default();
    before.edit_panes(Some(9), |p| {
        p.brackets = true;
        p.show_dots = false;
    });
    before.save().unwrap();
    let raw = current().unwrap();
    let selected = profile.settings.iter().map(|r| r.section.clone()).collect();
    let fonts = ["consolas".to_owned()].into_iter().collect();
    let plan = |settings: &Settings, replacement: Option<&str>| {
        Preview::build(settings, &profile, &selected, [4, 9], &fonts, replacement)
    };
    let unchanged = plan(&before, None);
    assert_eq!(unchanged.skipped.len(), 1);
    assert!(unchanged.draft.columns.font_family.is_none());
    let preview = plan(&before, Some("Consolas"));
    assert!(preview.skipped.is_empty());
    assert_eq!(
        preview.draft.columns.font_family.as_deref(),
        Some("Consolas")
    );
    assert!(preview.draft.pane_options(4).drive_bar && !preview.draft.pane_options(9).drive_bar);
    assert_eq!(
        preview.draft.pane_options(9).navigation,
        Some(Navigation::Tree)
    );
    assert!(!preview.draft.pane_options(9).show_dots);
    assert_eq!(preview.draft.columns_for(4).local.sort[0].id, "size");
    assert!(preview.draft.columns_for(4).local.sort[0].descending);
    assert_eq!(preview.draft.columns_for(4).local.fields[2].width, 123);
    assert_eq!(preview.draft.imported.tabs[0].len(), 2);
    let first = publish(&before, &raw, preview.draft).unwrap().unwrap();
    let once = current().unwrap();
    let second = plan(&first, Some("Consolas"));
    assert!(publish(&first, &once, second.draft).unwrap().is_none());
    assert_eq!(current().unwrap(), once);
    let mut later = first;
    later.language = "ru";
    let restored = restore(&later, &once).unwrap();
    assert_eq!(restored.language, "ru");
    assert!(restored.columns.named.is_empty());
    assert_eq!(restored.pane_options(9), before.pane_options(9));
}
