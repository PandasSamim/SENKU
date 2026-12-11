//! `CREATE DATABASE`, `USE`, `SHOW DATABASES` and `DROP DATABASE` keep each
//! database in its own page/catalog pair next to the session file.

use senkudb_core::executor::{Database, QueryResult};
use senkudb_core::value::Value;

fn rows(result: &QueryResult) -> &[Vec<Value>] {
    result.rows().expect("row result").1
}

#[test]
fn databases_are_created_switched_and_dropped() {
    let dir = tempfile::tempdir().expect("temp dir");
    let main = dir.path().join("main.db");
    let mut db = Database::open(&main).expect("open main");
    assert_eq!(db.database_name(), "main");

    db.execute("CREATE DATABASE school").expect("create school");
    let listed = db.execute("SHOW DATABASES").expect("show databases");
    let names: Vec<String> = rows(&listed[0])
        .iter()
        .map(|row| row[0].to_string())
        .collect();
    assert!(names.contains(&"main".to_string()));
    assert!(names.contains(&"school".to_string()));

    db.execute("USE school").expect("use school");
    assert_eq!(db.database_name(), "school");
    db.execute("CREATE TABLE pupils (id INT PRIMARY KEY, name VARCHAR(20))")
        .expect("create table");
    db.execute("INSERT INTO pupils VALUES (1, 'Ada')")
        .expect("insert");

    let current = db.execute("SELECT DATABASE()").expect("database()");
    assert_eq!(rows(&current[0])[0][0], Value::Text("school".into()));

    // Switching back must leave the school database intact.
    db.execute("USE main").expect("use main");
    assert_eq!(db.database_name(), "main");
    let tables = db.execute("SHOW TABLES").expect("show tables");
    assert!(rows(&tables[0]).is_empty(), "main should still be empty");

    // A transaction locks the session to its database.
    db.begin().expect("begin");
    assert!(db.execute("USE school").is_err());
    db.rollback().expect("rollback");

    db.execute("USE school").expect("use school again");
    let count = db.execute("SELECT COUNT(*) FROM pupils").expect("count");
    assert_eq!(rows(&count[0])[0][0], Value::Int(1));

    db.execute("USE main").expect("use main");
    db.execute("DROP DATABASE school").expect("drop school");
    let listed = db.execute("SHOW DATABASES").expect("show databases");
    let names: Vec<String> = rows(&listed[0])
        .iter()
        .map(|row| row[0].to_string())
        .collect();
    assert!(!names.contains(&"school".to_string()));
    assert!(db.execute("USE school").is_err(), "school is gone");
}

#[test]
fn unknown_database_and_bad_names_are_rejected() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut db = Database::open(dir.path().join("main.db")).expect("open main");
    assert!(db.execute("USE ghost").is_err());
    assert!(db.execute("CREATE DATABASE bad name").is_err());
    assert!(db.execute("DROP DATABASE ghost").is_err());
    db.execute("CREATE DATABASE twice").expect("create");
    assert!(db.execute("CREATE DATABASE twice").is_err());
}
