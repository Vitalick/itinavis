use super::{
    api::{Failure, Response},
    query::{self, Stop},
};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

fn database() -> (tempfile::TempDir, PathBuf) {
    // An empty regular file is an empty SQLite database. These UI tests go
    // through the installed DLL without a second copy of SQLite in the host.
    let temp = crate::tests::unlinked_tempdir();
    let path = temp.path().join("Данные.sqlite");
    fs::write(&path, []).unwrap();
    (temp, path)
}

fn run(path: &Path, sql: &str) -> Response {
    query::run(path, sql, 100, &Stop::default())
}

#[test]
fn plugin_returns_utf8_and_rejects_writes_before_execution() {
    let (_temp, path) = database();
    let table = run(&path, "SELECT 'Привет' AS текст, NULL, 42").unwrap();
    assert_eq!(table.columns[0], "текст");
    assert_eq!(table.rows[0], ["Привет", "NULL", "42"]);
    assert_eq!(
        run(&path, "CREATE TABLE t(x)").unwrap_err(),
        Failure::OneQuery
    );
    assert_eq!(
        run(&path, "SELECT 1; SELECT 2").unwrap_err(),
        Failure::OneQuery
    );
    assert_eq!(fs::metadata(path).unwrap().len(), 0);
}

#[test]
fn a_large_query_has_row_cell_and_sql_limits() {
    let (_temp, path) = database();
    let result = run(
        &path,
        "WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n) SELECT i FROM n",
    )
    .unwrap();
    assert_eq!(result.rows.len(), 100);
    assert!(result.limited);
    let result = run(&path, "SELECT printf('%10000s', 'a')").unwrap();
    assert!(result.limited);
    assert!(result.rows[0][0].len() < 4200);
    assert_eq!(run(&path, &" ".repeat(70_000)).unwrap_err(), Failure::Limit);
}

#[test]
fn long_statement_cancels_without_breaking_next_query() {
    let (_temp, path) = database();
    let stop = Stop::default();
    let flag = stop.clone();
    let cancel = thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        flag.cancel();
    });
    let start = Instant::now();
    let error = query::run(
        &path,
        "WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n) SELECT count(*) FROM n",
        100,
        &stop,
    )
    .unwrap_err();
    cancel.join().unwrap();
    assert_eq!(error, Failure::Cancelled);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(run(&path, "SELECT 42").unwrap().rows[0][0], "42");
}

#[gpui_kit::test]
async fn query_window_executes_only_after_user_action(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{AppContext, test::TestWindowExt};
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Mac,
        target: gpui_kit::PlatformTarget::Native,
    });
    let (_temp, path) = database();
    cx.background_executor.allow_parking();
    let (window, view) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| super::Console::new(Some(path), win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("sql-open").visible());
        assert!(view.read(cx).table.is_none());
        win.click("sql-run", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let console = view.read(cx);
        assert!(console.stop.is_none());
        let table = console.table.as_ref().expect("query result");
        assert_eq!(table.columns, ["type", "name", "tbl_name", "sql"]);
        assert!(table.rows.is_empty());
        assert!(win.find(("sql-cell", 1usize)).visible());
    })
    .unwrap();
    for key in ["cmd-enter", "ctrl-enter"] {
        let query = format!("SELECT '{key}'");
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            let input = view.read(cx).sql.clone();
            input.update(cx, |i, cx| {
                i.set_value(query.clone(), win, cx);
                i.focus(win, cx);
            });
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let console = view.read(cx);
            assert_eq!(console.sql.read(cx).value().as_str(), query);
            assert_eq!(
                console.table.as_ref().expect("query result").rows[0][0],
                key
            );
        });
    }
}
