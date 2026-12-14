use super::query::{self, Failure, Stop};
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

fn database() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Данные.sqlite");
    let writer = Connection::open(&path).unwrap();
    writer
        .execute_batch(
            "CREATE TABLE sample (n INTEGER, value TEXT); INSERT INTO sample VALUES(42, 'Привет');",
        )
        .unwrap();
    (temp, path)
}

fn run(path: &Path, sql: &str) -> Result<query::Table, Failure> {
    query::run(path, sql, 100, &Stop::default())
}

#[test]
fn single_readonly_statement_preserves_types_and_ignores_trailing_comments() {
    let (_temp, path) = database();
    let table = run(
        &path,
        "SELECT n, value, NULL, x'0011', 'a;b' FROM sample; -- done",
    )
    .unwrap();
    assert_eq!(table.rows[0], ["42", "Привет", "NULL", "BLOB · 2 B", "a;b"]);
    assert!(!table.limited);
    assert_eq!(run(&path, super::SCHEMA).unwrap().rows[0][1], "sample");
    assert_eq!(
        run(&path, "SELECT count(*) FROM sample").unwrap().rows[0][0],
        "1"
    );
    assert_eq!(
        run(&path, "SELECT * FROM sample WHERE false")
            .unwrap()
            .columns,
        ["n", "value"]
    );
}

#[test]
fn writes_pragmas_attaches_and_second_statements_cannot_change_files() {
    let (temp, path) = database();
    let before = fs::read(&path).unwrap();
    let other = temp.path().join("other.db");
    for statement in [
        "DELETE FROM sample",
        "UPDATE sample SET n = 0 RETURNING n",
        "PRAGMA user_version=9",
        "CREATE TEMP TABLE extra(n)",
        "SELECT 1; SELECT 2",
        "BEGIN",
        "SELECT load_extension('invalid')",
        &format!("ATTACH '{}' AS extradb", other.display()),
        &format!("VACUUM INTO '{}'", other.display()),
    ] {
        assert!(run(&path, statement).is_err(), "{statement}");
    }
    assert!(run(&other, "SELECT 1").is_err());
    assert!(!other.exists());
    assert_eq!(fs::read(&path).unwrap(), before);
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
    assert_eq!(run(&path, "SELECT n FROM sample").unwrap().rows[0][0], "42");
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
        assert_eq!(table.rows[0][1], "sample");
        assert!(win.find(("sql-cell", 101usize)).visible());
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
