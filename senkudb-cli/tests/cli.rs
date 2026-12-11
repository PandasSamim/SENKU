//! CLI integration tests: batch SQL, scripts, CSV export, weak/ISA schemas,
//! constraints, views, relational algebra and normalization commands.

use std::fs;
use std::process::{Command, Output};

fn senkudb(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_senkudb"))
        .args(args)
        .output()
        .expect("run senkudb")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn run(sql: &str) -> String {
    let output = senkudb(&["--ephemeral", "-e", sql]);
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        stdout(&output),
        stderr(&output)
    );
    stdout(&output)
}

#[test]
fn runs_sql_batches() {
    let out = run("CREATE TABLE t (id INT PRIMARY KEY, name VARCHAR(10)); \
         INSERT INTO t VALUES (1,'ada'),(2,'bob'); \
         SELECT * FROM t ORDER BY id;");
    assert!(out.contains("table 't' created"));
    assert!(out.contains("INSERT 2 row(s)"));
    assert!(out.contains("ada"));
    assert!(out.contains("bob"));
    assert!(out.contains("2 row(s)"));
}

#[test]
fn handles_weak_entities_and_isa() {
    let out = run(
        "CREATE TABLE person (id INT PRIMARY KEY, name VARCHAR(10)); \
         CREATE TABLE student (id INT, gpa NUMBER) INHERITS (person); \
         INSERT INTO student VALUES (1, 'ada', 3.9); \
         SELECT * FROM person; \
         CREATE TABLE room (id INT PRIMARY KEY); \
         CREATE TABLE bed (id INT, room_id INT, label VARCHAR(5)) WEAK OF room; \
         INSERT INTO room VALUES (1); \
         INSERT INTO bed VALUES (1, 1, 'a'); \
         DELETE FROM room WHERE id = 1; \
         SELECT COUNT(*) FROM bed;",
    );
    assert!(out.contains("ada"));
    assert!(out.contains("0"));
}

#[test]
fn enforces_check_and_foreign_keys() {
    let out = run(
        "CREATE TABLE dept (id INT PRIMARY KEY, budget NUMBER CHECK (budget >= 0)); \
         CREATE TABLE emp (id INT PRIMARY KEY, dept_id INT REFERENCES dept(id) ON DELETE CASCADE); \
         INSERT INTO dept VALUES (1, 10); \
         INSERT INTO emp VALUES (1, 1); \
         DELETE FROM dept WHERE id = 1; \
         SELECT COUNT(*) FROM emp;",
    );
    assert!(out.contains("0"));
}

#[test]
fn views_and_relational_algebra() {
    let out = run("CREATE TABLE a (x INT); CREATE TABLE b (x INT); \
         INSERT INTO a VALUES (1),(2),(3); INSERT INTO b VALUES (2),(3),(4); \
         CREATE VIEW v AS SELECT x FROM a WHERE x > 1; \
         SELECT * FROM v ORDER BY x; \
         PROJECT[x](SELECT[x > 1](a));");
    assert!(out.contains("2"));
    assert!(out.contains("3"));
}

#[test]
fn normalizes_schemas() {
    let out = run(".theory normalize A B C ; AB->C, C->A");
    assert!(out.contains("candidate keys"));
    assert!(out.contains("{A, B}"));
    assert!(out.contains("{B, C}"));
    assert!(out.contains("normal form: 3NF"));
    assert!(out.contains("BCNF decomposition"));
    assert!(out.contains("3NF lossless: true"));
}

#[test]
fn executes_scripts_and_exports_csv() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("setup.sql");
    fs::write(
        &script,
        "CREATE TABLE t (id INT, name VARCHAR(10));\n\
         INSERT INTO t VALUES (1, 'ada'), (2, NULL);\n\
         SELECT * FROM t ORDER BY id;\n",
    )
    .unwrap();
    let csv = dir.path().join("out.csv");
    let output = senkudb(&[
        "--ephemeral",
        "--csv",
        csv.to_str().unwrap(),
        script.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let exported = fs::read_to_string(&csv).unwrap();
    assert!(exported.contains("id,name"));
    assert!(exported.contains("1,ada"));
    assert!(exported.contains("2,"));
}

#[test]
fn persists_databases_between_runs() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("persist.db");
    let db_arg = db.to_str().unwrap();
    let first = senkudb(&[
        "--db",
        db_arg,
        "-e",
        "CREATE TABLE t (id INT PRIMARY KEY, name VARCHAR(10)); INSERT INTO t VALUES (1,'ada');",
    ]);
    assert!(first.status.success(), "{}", stderr(&first));
    let second = senkudb(&["--db", db_arg, "-e", "SELECT * FROM t"]);
    assert!(second.status.success(), "{}", stderr(&second));
    assert!(stdout(&second).contains("ada"));
    let described = senkudb(&["--db", db_arg, "-e", "SHOW TABLES; DESCRIBE t"]);
    assert!(described.status.success(), "{}", stderr(&described));
    assert!(stdout(&described).contains("TABLE_NAME"));
    assert!(stdout(&described).contains("COLUMN_NAME"));
    assert!(stdout(&described).contains("name"));
}

#[test]
fn reports_errors_with_nonzero_exit() {
    let output = senkudb(&["--ephemeral", "-e", "SELECT * FROM missing"]);
    assert!(!output.status.success());
    assert!(stdout(&output).contains("error"));
}
