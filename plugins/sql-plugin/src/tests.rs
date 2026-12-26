use super::{
    api::{Failure, Response},
    query::{self, Stop},
};
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[test]
fn database_path_round_trip_preserves_native_file_names() {
    let path = Path::new("Данные.sqlite");
    let bytes = super::api::encode_path(path).unwrap();
    assert_eq!(super::api::decode_path(bytes), Ok(path));
    let invalid_utf8 = b"\xff.sqlite";
    #[cfg(unix)]
    assert_eq!(
        super::api::encode_path(super::api::decode_path(invalid_utf8).unwrap()).unwrap(),
        invalid_utf8
    );
    #[cfg(not(unix))]
    assert_eq!(super::api::decode_path(invalid_utf8), Err(Failure::File));
}

fn empty_database() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Данные.sqlite");
    fs::write(&path, []).unwrap();
    // SQLITE_OPEN_NOFOLLOW also rejects the /var symlink in macOS TMPDIR.
    #[cfg(unix)]
    let path = path.canonicalize().unwrap();
    (temp, path)
}

fn database() -> (tempfile::TempDir, PathBuf) {
    let (temp, path) = empty_database();
    let writer = Connection::open(&path).unwrap();
    writer
        .execute_batch(
            "CREATE TABLE sample (n INTEGER, value TEXT); INSERT INTO sample VALUES(42, 'Привет');",
        )
        .unwrap();
    (temp, path)
}

unsafe extern "C" fn keep_running(_: usize) -> u8 {
    0
}

fn run(path: &Path, sql: &str) -> Response {
    query::run(
        path,
        sql,
        100,
        &Stop {
            context: 0,
            cancelled: keep_running,
        },
    )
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
    assert_eq!(
        run(&path, "SELECT type, name FROM sqlite_schema ORDER BY name")
            .unwrap()
            .rows[0][1],
        "sample"
    );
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
    assert_eq!(run(&other, "SELECT 1").unwrap_err(), Failure::File);
    assert!(!other.exists());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn read_only_queries_on_empty_databases_reject_mutations() {
    let (_temp, path) = empty_database();
    let table = run(&path, "SELECT 'Привет' AS текст, NULL, 42").unwrap();
    assert_eq!(table.rows[0], ["Привет", "NULL", "42"]);
    assert_eq!(
        run(&path, "CREATE TABLE t(x)").unwrap_err(),
        Failure::OneQuery
    );
    assert_eq!(fs::metadata(path).unwrap().len(), 0);
}
