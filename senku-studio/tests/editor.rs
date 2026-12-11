//! Headless checks for the SQL editor bridge: CSV/XLSX import and export.

use senku_studio::session::Session;
use senku_studio::views::editor::{export_csv, export_xlsx, import_sheet, read_spreadsheet};
use senku_studio::LaunchOptions;
use senkudb_core::value::Value;
use std::path::PathBuf;

fn bootstrap(dir: &std::path::Path) -> Session {
    let (session, warning) = Session::bootstrap(&LaunchOptions {
        db_path: dir.join("studio.db"),
        ephemeral: false,
    });
    assert!(warning.is_none(), "{:?}", warning);
    session
}

#[test]
fn reads_csv_sheets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data.csv");
    std::fs::write(&path, "id,name\n1,ada\n2,grace\n").unwrap();
    let sheets = read_spreadsheet(&path).unwrap();
    assert_eq!(sheets.len(), 1);
    assert_eq!(sheets[0].0, vec!["id".to_string(), "name".to_string()]);
    assert_eq!(sheets[0].1.len(), 2);
    assert_eq!(sheets[0].1[1], vec!["2".to_string(), "grace".to_string()]);
}

#[test]
fn imports_csv_rows_into_a_table() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    session
        .execute("CREATE TABLE people (id INT, name VARCHAR(30))")
        .unwrap();
    let path = dir.path().join("people.csv");
    std::fs::write(&path, "id,name\n10,ada\n11,grace\n").unwrap();

    let inserted = import_sheet(&mut session.db, &path, "people").unwrap();
    assert_eq!(inserted, 2);

    let results = session
        .execute("SELECT name FROM people ORDER BY id")
        .unwrap();
    match &results[0] {
        senkudb_core::executor::QueryResult::Rows { rows, .. } => {
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0][0], Value::Text("ada".into()));
        }
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn exports_csv_and_xlsx() {
    let dir = tempfile::tempdir().unwrap();
    let columns = vec!["id".to_string(), "name".to_string()];
    let rows = vec![
        vec![Value::Int(1), Value::Text("ada".into())],
        vec![Value::Int(2), Value::Null],
    ];

    let csv_path = dir.path().join("out.csv");
    export_csv(&csv_path, &columns, &rows).unwrap();
    let text = std::fs::read_to_string(&csv_path).unwrap();
    assert!(text.contains("id,name"));
    assert!(text.contains("1,ada"));

    let xlsx_path = dir.path().join("out.xlsx");
    export_xlsx(&xlsx_path, &columns, &rows).unwrap();
    assert!(xlsx_path.exists());
    assert!(std::fs::metadata(&xlsx_path).unwrap().len() > 0);

    // The exported workbook can be read back with calamine.
    let sheets = read_spreadsheet(&xlsx_path).unwrap();
    assert_eq!(sheets[0].0, columns);
    assert_eq!(sheets[0].1.len(), 2);
    assert_eq!(sheets[0].1[0][1], "ada");
}

#[test]
fn background_worker_commits_and_refreshes_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    session
        .execute("CREATE TABLE jobs (id INT PRIMARY KEY, label VARCHAR(20))")
        .unwrap();

    session
        .start_query("INSERT INTO jobs VALUES (1, 'worker')".into(), 0)
        .unwrap();
    let outcome = loop {
        if let Some(outcome) = session.poll_query() {
            break outcome;
        }
        std::thread::yield_now();
    };
    assert_eq!(outcome.tab, 0);
    outcome.results.expect("worker statement");
    assert!(!session.is_busy());

    // The refreshed session sees the row the worker committed.
    let results = session.execute("SELECT label FROM jobs").unwrap();
    match &results[0] {
        senkudb_core::executor::QueryResult::Rows { rows, .. } => {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0][0], Value::Text("worker".into()));
        }
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn exported_csv_round_trips_through_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    session
        .execute("CREATE TABLE nums (id INT, label VARCHAR(20))")
        .unwrap();
    let columns = vec!["id".to_string(), "label".to_string()];
    let rows = vec![vec![Value::Int(7), Value::Text("seven".into())]];
    let path = dir.path().join("nums.csv");
    export_csv(&path, &columns, &rows).unwrap();
    assert_eq!(import_sheet(&mut session.db, &path, "nums").unwrap(), 1);
    let results = session.execute("SELECT label FROM nums").unwrap();
    match &results[0] {
        senkudb_core::executor::QueryResult::Rows { rows, .. } => {
            assert_eq!(rows[0][0], Value::Text("seven".into()));
        }
        other => panic!("unexpected result {other:?}"),
    }
}
