//! A connection lives only for one background query. No connection or SQL
//! text is shared with the shell, file panels or a subsequent request.
use rusqlite::{
    Batch, Connection, OpenFlags,
    config::DbConfig,
    fallible_iterator::FallibleIterator,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    types::ValueRef,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) const LIMITS: [usize; 3] = [100, 500, 2000];
const MAX_COLUMNS: usize = 96;
const MAX_CELL: usize = 4096;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_SQL: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub(super) struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub limited: bool,
    pub elapsed: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failure {
    File,
    Cancelled,
    TimedOut,
    OneQuery,
    Limit,
    Sql(String),
}
impl From<rusqlite::Error> for Failure {
    fn from(error: rusqlite::Error) -> Self {
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::AuthorizationForStatementDenied) {
            Self::OneQuery
        } else {
            Self::Sql(short(&error.to_string(), &mut false))
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    fn check(&self, start: Instant) -> Result<(), Failure> {
        if self.0.load(Ordering::Acquire) {
            Err(Failure::Cancelled)
        } else if start.elapsed() >= TIMEOUT {
            Err(Failure::TimedOut)
        } else {
            Ok(())
        }
    }
}

fn authorize(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Select | AuthAction::Recursive => Authorization::Allow,
        // SQLite reports no database for count(*) and recursive CTE scans.
        // ATTACH and changes to the temp schema are denied separately.
        AuthAction::Read { .. } if matches!(context.database_name, Some("main") | None) => {
            Authorization::Allow
        }
        AuthAction::Function { function_name }
            if ![
                "load_extension",
                "readfile",
                "writefile",
                "fts3_tokenizer",
                "eval",
                "edit",
                "shell",
            ]
            .iter()
            .any(|name| name.eq_ignore_ascii_case(function_name)) =>
        {
            Authorization::Allow
        }
        _ => Authorization::Deny,
    }
}

fn open(path: &Path) -> Result<Connection, Failure> {
    if !path.is_absolute() {
        return Err(Failure::File);
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return Err(Failure::File);
        };
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return Err(Failure::File);
        }
    }
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && !m.is_symlink())
    {
        return Err(Failure::File);
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    if !db.is_readonly("main")? {
        return Err(Failure::File);
    }
    db.busy_timeout(Duration::from_millis(750))?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")?;
    for (limit, size) in [
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_SQL as i32),
        (Limit::SQLITE_LIMIT_LENGTH, 8 * 1024 * 1024),
        (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 32),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 80),
        (Limit::SQLITE_LIMIT_VDBE_OP, 100_000),
        (Limit::SQLITE_LIMIT_WORKER_THREADS, 0),
    ] {
        db.set_limit(limit, size)?;
    }
    db.authorizer(Some(authorize));
    Ok(db)
}

fn short(text: &str, limited: &mut bool) -> String {
    let mut value = if text.len() > MAX_CELL {
        *limited = true;
        format!("{}…", &text[..text.floor_char_boundary(MAX_CELL)])
    } else {
        text.to_string()
    };
    if value.contains(char::is_control) {
        value = value.replace(char::is_control, " ");
    }
    value
}
fn display(value: ValueRef<'_>, limited: &mut bool) -> String {
    match value {
        ValueRef::Null => "NULL".into(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(n) => n.to_string(),
        ValueRef::Text(bytes) => {
            let prefix = &bytes[..bytes.len().min(MAX_CELL + 4)];
            short(&String::from_utf8_lossy(prefix), limited)
        }
        ValueRef::Blob(bytes) => format!("BLOB · {} B", bytes.len()),
    }
}

pub(super) fn run(path: &Path, sql: &str, limit: usize, stop: &Stop) -> Result<Table, Failure> {
    let start = Instant::now();
    stop.check(start)?;
    if !LIMITS.contains(&limit) || sql.len() > MAX_SQL {
        return Err(Failure::Limit);
    }
    if sql.trim().is_empty() || sql.contains('\0') {
        return Err(Failure::OneQuery);
    }
    let db = open(path)?;
    let interrupt = stop.clone();
    db.progress_handler(1_000, Some(move || interrupt.check(start).is_err()));
    let result = read(&db, sql, limit, stop, start);
    stop.check(start)?;
    result
}

fn read(
    db: &Connection,
    sql: &str,
    limit: usize,
    stop: &Stop,
    start: Instant,
) -> Result<Table, Failure> {
    let mut batch = Batch::new(db, sql);
    let mut statement = batch.next()?.ok_or(Failure::OneQuery)?;
    if !statement.readonly() || statement.column_count() == 0 || batch.next()?.is_some() {
        return Err(Failure::OneQuery);
    }
    let width = statement.column_count();
    if width > MAX_COLUMNS {
        return Err(Failure::Limit);
    }
    let mut limited = false;
    let columns = statement
        .column_names()
        .into_iter()
        .map(|name| short(name, &mut limited))
        .collect::<Vec<_>>();
    let mut bytes = columns.iter().map(String::len).sum::<usize>();
    let mut rows = Vec::new();
    let mut cursor = statement.query([])?;
    while let Some(row) = cursor.next()? {
        stop.check(start)?;
        if rows.len() == limit {
            limited = true;
            break;
        }
        let mut cells = Vec::with_capacity(width);
        for i in 0..width {
            let text = display(row.get_ref(i)?, &mut limited);
            bytes += text.len() + std::mem::size_of::<String>();
            cells.push(text);
        }
        if bytes > MAX_BYTES {
            limited = true;
            break;
        }
        rows.push(cells);
    }
    Ok(Table {
        columns,
        rows,
        limited,
        elapsed: start.elapsed(),
    })
}
